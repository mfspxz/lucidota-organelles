# Frozen CANON test data

The four JSONL files and MIT [LICENSE](LICENSE) are byte-for-byte copies from
[mfspxz/lucidota-canon at 0475c9c18e74d427b369e19fa03cb3730314e3d8](https://github.com/mfspxz/lucidota-canon/tree/0475c9c18e74d427b369e19fa03cb3730314e3d8).

CI copies these files into a temporary directory and verifies the SHA-256 of
the ordered checksum list before exposing them to tests. To reproduce the digest
from this directory, run

```sh
sha256sum constitution.jsonl contracts.jsonl decisions.jsonl supersessions.jsonl | sha256sum
```

Expected digest is `1fd00d6a38919df0cbd1e36c0eb85a429da0c2248fa368a851a3798e308f1896`.
