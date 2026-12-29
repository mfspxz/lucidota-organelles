# ref-diffusion (codon `df`)
ALGOS diffusion_forcing.py exact port (batch7). Ops: `schedule {T,schedule?}`, `add_noise|loss {x0,t_seq,alpha_bars,epsilon[,eps_pred]}` (numpy RNG epsilon supplied), `weighting {t,T,alpha_bars?}`, `sample_t {N,T,clean_prefix?,draws}`.
