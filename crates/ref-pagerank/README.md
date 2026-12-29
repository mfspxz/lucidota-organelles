# ref-pagerank (codon `pr`)
Inventory A01 PageRank + A02 Personalized PageRank, ported from pattern-analysis-10x w1 pagerank.rs. Ops: `pagerank {n,edges}`, `ppr {n,edges,seeds}`. Invoke: `echo '{"op":"pagerank","input":{"n":4,"edges":[[0,1],[1,2],[2,0],[3,0]]}}' | cargo run -q -p ref-pagerank`
