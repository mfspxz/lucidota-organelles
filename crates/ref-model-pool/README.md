# ref-model-pool (codon `mp`)
ALGOS model_pool.py exact port (batch6). Ops: `tiers {}`, `simulate {ram_ceiling_mb?,actions:[{action:load|load_with_eviction|is_loaded,model:name|{name,ram_mb,tier}}]}` (stateless sequence; errors reported per action, source raises).
