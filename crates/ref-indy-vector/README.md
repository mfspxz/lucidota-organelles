# ref-indy-vector (codon `iv`)
ALGOS indy_learning_vector.py exact port (batch6). Ops: `tokenize {text}`, `chunk {text,max_tokens?,overlap_tokens?,source_ref?}`, `ontology_hits {text,terms?}`, `learning_vector {chunks,source_ref,terms?}`, `lora_rows {chunks,source_ref,limit?}`; terms default to DEFAULT_TERMS fallback (supply load_go_terms() output for OFFICIAL_ONTOLOGY.json terms).
