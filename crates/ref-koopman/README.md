# ref-koopman (codon `ko`)
ALGOS koopman_operator.py exact port (batch8). Ops: `lift {x,degree?}`, `dmd {X,X_prime,rank?}`/`fit {trajectory,rank?}` (complex [re,im]; Gram-Jacobi SVD + complex QR eig; rank-deficient X rejected), `forecast|reconstruction {K real,...}`.
