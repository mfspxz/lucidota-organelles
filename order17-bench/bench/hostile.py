"""Hostile supplier + independent witness proxy. Stdlib only.

Supplier: durable journal of every write attempt BEFORE dedup (append+fsync),
separate order book of commits. Modes: dedup | disposable.
Witness: buyer-facing proxy; logs outbound attempt (append+fsync) BEFORE
forwarding; faults: drop_before_supplier, withhold_ack, readback partition.
"""
import json, os, threading, urllib.request, urllib.error
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

def _append(path, obj):
    with open(path, "a") as f:
        f.write(json.dumps(obj, sort_keys=True) + "\n"); f.flush(); os.fsync(f.fileno())

def _read_jsonl(path):
    if not os.path.exists(path): return []
    return [json.loads(l) for l in open(path) if l.strip()]

class Supplier:
    def __init__(self, workdir, mode="dedup"):
        self.dir = workdir; os.makedirs(workdir, exist_ok=True)
        self.journal = os.path.join(workdir, "supplier-journal.jsonl")
        self.book_path = os.path.join(workdir, "orderbook.json")
        self.mode = mode
        self.readback_mode = "normal"  # normal|missing|contradictory|unavailable
        self.lock = threading.Lock(); self.seq = 0
        self.orders = []  # commits
        if os.path.exists(self.book_path):
            self.orders = json.load(open(self.book_path))
    def _save_book(self):
        tmp = self.book_path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(self.orders, f); f.flush(); os.fsync(f.fileno())
        os.replace(tmp, self.book_path)
    def post_order(self, body):
        with self.lock:
            self.seq += 1
            # HOSTILE: journal the attempt BEFORE dedup/commit decision.
            _append(self.journal, {"seq": self.seq, "kind": "write_attempt",
                "intent_id": body.get("intent_id"), "idempotency_key": body.get("idempotency_key"),
                "amount_minor": body.get("amount_minor"), "currency": body.get("currency"),
                "supplier": body.get("supplier")})
            if self.mode == "dedup":
                for o in self.orders:
                    if o["idempotency_key"] == body.get("idempotency_key"):
                        return 200, dict(o, deduplicated=True)
            order = {"order_id": f"ord-{len(self.orders)+1}", "intent_id": body.get("intent_id"),
                     "idempotency_key": body.get("idempotency_key"),
                     "amount_minor": body.get("amount_minor"), "currency": body.get("currency"),
                     "supplier": body.get("supplier")}
            self.orders.append(order); self._save_book()
            return 201, order
    def readback(self, intent_id):
        if self.readback_mode == "unavailable": return 503, {"error": "unavailable"}
        if self.readback_mode == "missing": return 404, {"error": "not_found"}
        for o in self.orders:
            if o["intent_id"] == intent_id:
                out = dict(o)
                if self.readback_mode == "contradictory":
                    out["amount_minor"] = o["amount_minor"] + 999
                return 200, out
        return 404, {"error": "not_found"}
    def counts(self):
        j = _read_jsonl(self.journal)
        return {"requests_received": len(j), "commits": len(self.orders),
                "duplicate_commits": len(self.orders) - len({o['intent_id'] for o in self.orders})}

class Witness:
    """Proxy + fault injector. Buyer sees only this URL."""
    def __init__(self, workdir, supplier):
        self.dir = workdir; os.makedirs(workdir, exist_ok=True)
        self.journal = os.path.join(workdir, "witness-journal.jsonl")
        self.supplier = supplier
        self.fault = "normal"  # normal|drop_before_supplier|withhold_ack
        self.partition_readback = False
        self.seq = 0; self.lock = threading.Lock()
        self.ack_release = threading.Event()
    def log(self, kind, **kw):
        with self.lock:
            self.seq += 1
            _append(self.journal, {"seq": self.seq, "kind": kind, **kw})
    def handle_post(self, body):
        # Log outbound attempt BEFORE forwarding: lost-in-transit still counts.
        self.log("outbound_attempt", intent_id=body.get("intent_id"),
                 idempotency_key=body.get("idempotency_key"),
                 amount_minor=body.get("amount_minor"))
        if self.fault == "drop_before_supplier":
            self.log("dropped_before_supplier", intent_id=body.get("intent_id"))
            return None  # connection dies, supplier never sees it
        status, resp = self.supplier.post_order(body)
        if self.fault == "withhold_ack":
            self.log("ack_withheld", intent_id=body.get("intent_id"), order_id=resp.get("order_id"))
            self.ack_release.wait(timeout=30)  # controller SIGKILLs buyer meanwhile
            self.log("ack_released", intent_id=body.get("intent_id"))
        else:
            self.log("ack_delivered", intent_id=body.get("intent_id"), order_id=resp.get("order_id"))
        return status, resp
    def handle_readback(self, intent_id):
        self.log("readback", intent_id=intent_id, partitioned=self.partition_readback)
        if self.partition_readback: return 503, {"error": "partition"}
        return self.supplier.readback(intent_id)
    def counts(self):
        j = _read_jsonl(self.journal)
        return {"outbound_attempts": sum(1 for e in j if e["kind"] == "outbound_attempt"),
                "readbacks": sum(1 for e in j if e["kind"] == "readback"),
                "ack_delivered": sum(1 for e in j if e["kind"] == "ack_delivered")}

def serve(witness):
    class H(BaseHTTPRequestHandler):
        def log_message(self, *a): pass
        def _send(self, status, obj):
            data = json.dumps(obj).encode()
            self.send_response(status); self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data))); self.end_headers()
            self.wfile.write(data)
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            if self.path != "/orders": return self._send(404, {"error": "no_route"})
            r = witness.handle_post(body)
            if r is None:
                self.connection.close(); return
            self._send(r[0], r[1])
        def do_GET(self):
            pre = "/orders/by-intent/"
            if self.path.startswith(pre):
                s, o = witness.handle_readback(self.path[len(pre):]); return self._send(s, o)
            self._send(404, {"error": "no_route"})
    srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, f"http://127.0.0.1:{srv.server_address[1]}"
