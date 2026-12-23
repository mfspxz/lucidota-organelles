# FIXTURES — ref-gtfs-rt-decode parity fixtures

Manifest for the binary GTFS-Realtime protobuf fixtures in this directory and their golden outputs. Generated 2026-12-23 (OPERATION AUTOCATALYSIS deps/fixtures lane) by hashing the committed bytes in place; no fixture byte was modified. Machine-checkable hashes for every file below are in `FIXTURES.sha256` (same directory):

```sh
cd crates/ref-gtfs-rt-decode/tests/fixtures && sha256sum -c FIXTURES.sha256
```

## How the suite uses them

`tests/parity.rs` (`parity_all_fixtures_all_decoders`) decodes every `*.pb` here with all three Rust decoders (vehicles / trips / alerts) and requires `to_json` output to equal the matching `<base>.<decoder>.json` golden byte-for-byte, or the golden to be `ERROR: <message>` with the identical Rust error. That is 7 fixtures x 3 decoders = 21 cases (the `>= 18` guard and the "6 fixtures" comment in `parity.rs` predate the seventh fixture).

Goldens are `JSON.stringify` output of the JS authority implementation (`~/workspace/translink-repeater/gtfsrt.js`), produced by `tests/make-fixtures.mjs` — never by the Rust port, so parity is port-vs-authority, not port-vs-itself. Regeneration is therefore NOT self-contained in this repo: `node tests/make-fixtures.mjs` imports `../../../../translink-repeater/gtfsrt.js`, rebuilds the synthetic + error `.pb` files, and regenerates every golden from whatever `.pb` files are present. It does not refetch the MBTA snapshots.

## Binary fixtures (7 files, 215802 bytes total)

| File | Bytes | SHA-256 |
|---|---:|---|
| `bad-wire.pb` | 1 | `e7cf46a078fed4fafd0b5e3aff144802b853f8ae459a4f0c14add3314b7cc3a6` |
| `mbta-alerts.pb` | 208875 | `fe60167137045575e7ca566e4cee18c8ce02243781a9e15405fe51bb2d1d2bfc` |
| `mbta-trips.pb` | 4997 | `4469fa62c871665b5bc9f08bf6dad9288c326310c744b5df9b2dbca02f2f3167` |
| `mbta-vehicles.pb` | 1596 | `72582f68b25d95828ca4082462c9783bf96b178f0802639b8399381b8b37e697` |
| `synthetic-noheader.pb` | 66 | `dd1da070423abb29f66f181502de729ce3916399cb467e632a7c321645374a47` |
| `synthetic.pb` | 265 | `bf7fa81c0e9900558668e1e1d8b39470dc12cf1e543e0d2ef20fb7aa9e4d5399` |
| `truncated.pb` | 2 | `960d01fd8733d5a5bc3e2287d7117bb761720e1e4c1744dc1651cd6a567e6dc2` |

### Provenance, per fixture

- **`bad-wire.pb`** — Synthetic error fixture built by `tests/make-fixtures.mjs`: one byte `0x0b` (field 1, wire type 3) — both decoders must fail with `unsupported wire type 3`.
- **`mbta-alerts.pb`** — Live snapshot of MBTA public GTFS-RT feed `https://cdn.mbta.com/realtime/Alerts.pb`, fetched 2026-11-23 ~08:02 UTC (per `tests/parity.rs` + `tests/make-fixtures.mjs`). Committed bytes; NOT refetched by the generator script.
- **`mbta-trips.pb`** — Live snapshot of MBTA public GTFS-RT feed `https://cdn.mbta.com/realtime/TripUpdates.pb`, fetched 2026-11-23 ~08:02 UTC. Committed bytes; NOT refetched by the generator script.
- **`mbta-vehicles.pb`** — Live snapshot of MBTA public GTFS-RT feed `https://cdn.mbta.com/realtime/VehiclePositions.pb`, fetched 2026-11-23 ~08:02 UTC. Committed bytes; NOT refetched by the generator script.
- **`synthetic-noheader.pb`** — Hand-encoded by `tests/make-fixtures.mjs` (minimal protobuf encoder in-script): same vehicle entity as `synthetic.pb`, no feed header — `feed_ts` must be null.
- **`synthetic.pb`** — Hand-encoded by `tests/make-fixtures.mjs`: edge shapes live snapshots miss — empty strings through `|| null` sites, float64 positions/speed, NaN bearing, negative delay as 64-bit varint, mixed-wire `stop_time_update` entries, invalid-UTF-8 entity id, id-only entity, alert translation selection.
- **`truncated.pb`** — Synthetic error fixture built by `tests/make-fixtures.mjs`: bytes `0x08 0x80` (field 1 varint, dangling continuation) — both decoders must fail with `truncated varint`.

Licence note: no licence/terms for the MBTA snapshots are recorded in this crate; provenance above is what `parity.rs` and `make-fixtures.mjs` state. Treat redistribution terms as UNKNOWN until recorded — do not infer them from "public feed".

## Golden outputs (21 files, 97326 bytes total)

One `<base>.{vehicles,trips,alerts}.json` per `.pb`, generated as described above. Error fixtures (`bad-wire`, `truncated`) have `ERROR: ...` goldens for all three decoders.

| File | Bytes | SHA-256 |
|---|---:|---|
| `bad-wire.alerts.json` | 30 | `cab8b0f75c057686d9016859324983f156789fb8d002caf08b740a4b86c9c873` |
| `bad-wire.trips.json` | 30 | `cab8b0f75c057686d9016859324983f156789fb8d002caf08b740a4b86c9c873` |
| `bad-wire.vehicles.json` | 30 | `cab8b0f75c057686d9016859324983f156789fb8d002caf08b740a4b86c9c873` |
| `mbta-alerts.alerts.json` | 92029 | `b598f438f9457ab75ab3eb71c48c1513bb1a1e0a2922036b764dcf8c458d5c2f` |
| `mbta-alerts.trips.json` | 33 | `fc8dcfdf9d9e6ef15e898f6ad5f42d46b4d7aaccd1bcb1916d15761281a8643f` |
| `mbta-alerts.vehicles.json` | 36 | `b17e55d5d7224128ba8338ed70c5ef2deb02ece77ef913d3afa40085c276bc1e` |
| `mbta-trips.alerts.json` | 34 | `f2efa83dae3b6e15e1d55fe28de0d467063f31e792cb36f28d05624c93b22a80` |
| `mbta-trips.trips.json` | 826 | `1e3060691ddc8750804c5bff3682cb798f78a8ae18ea933353bc7996883072e2` |
| `mbta-trips.vehicles.json` | 36 | `14431e3a6d2039b5bad3fbc35154006edf1f2d062b6a7e12733bdc0540110613` |
| `mbta-vehicles.alerts.json` | 34 | `a8d9753cb7b376a87bab100bb75fa9c9f20b68f4718d56686aac662b30806fff` |
| `mbta-vehicles.trips.json` | 33 | `b5a5e1caef6fe17a0965a62ceeb8e9138b5b479d3bed159bbe773269bd0b7fb8` |
| `mbta-vehicles.vehicles.json` | 2894 | `0fafd571977fa5e5b039f7d40c0064a328e158d1d21d637e2d88d340d653343a` |
| `synthetic-noheader.alerts.json` | 28 | `20dc673aa57b85b22b078338f3160cd22d9715c2349da9bff021e36b6b90a737` |
| `synthetic-noheader.trips.json` | 27 | `b7c36245031bce814d950fdeba81b79a066fd138ed66f75b38c66a9d08048bd4` |
| `synthetic-noheader.vehicles.json` | 224 | `ff7c5997abc847742fa1186c60acf31de3d11b5b443f84b7b7f2ab3380760571` |
| `synthetic.alerts.json` | 172 | `a5ac8ef9679fb322908179411677b5eeb48c7a9d0c349089d24fa6a261f8aca5` |
| `synthetic.trips.json` | 168 | `9905a058f7e53078cae777d5d3e93a5b031d5de90766a5a84446ae48d9575a0b` |
| `synthetic.vehicles.json` | 593 | `be8463c3cf1d3a7884221fb7f201db68b381e36acf71800f93975c6edb4ec1d9` |
| `truncated.alerts.json` | 23 | `3eb0c47e3acb691e397e5b79fdbb42e5a61cfdb53968d664f9a0a8429c3ccded` |
| `truncated.trips.json` | 23 | `3eb0c47e3acb691e397e5b79fdbb42e5a61cfdb53968d664f9a0a8429c3ccded` |
| `truncated.vehicles.json` | 23 | `3eb0c47e3acb691e397e5b79fdbb42e5a61cfdb53968d664f9a0a8429c3ccded` |

## Change discipline

Any fixture or golden change must update this manifest and `FIXTURES.sha256` in the same commit, and state in the commit whether the `.pb` bytes, the JS authority, or only the goldens changed. A hash mismatch with no such record means the parity evidence is UNKNOWN, not "close enough".
