# ref-seen-dedup (codon `dx`)
krampus-express/krx-dedup + krx-core item (A47), ingest-etl/etl-epic dedup (A48) port (batch9). Ops: `item_id {title,url,summary}`, `normalize_url {url}`, `triple_id {subject,verb,object,valid_from,valid_to}`, `load {text,mode}`, `check {seen,ids}` (persistence supplied; A47 tolerate vs A48 fail-closed).
