# ref-runtime-caps (codon `rc`)
ALGOS runtime_caps.py exact port (batch5). Ops: `constants`, `clamp_int {x,lo,hi,name}`, `cap_text {s,limit?}`, `bounded_payload {payload,max_chars?}` (Python json.dumps shape; float repr may differ), `array_budget {sizes,max_elems?}` (sizes adaptation of getattr .size).
