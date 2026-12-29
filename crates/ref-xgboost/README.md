# ref-xgboost (codon `xg`)
ALGOS xgboost_objective.py exact port (batch6). Ops: `sigmoid {margin|margin[]}`, `grad_hess {y_true,margin}`, `leaf_weight {gradient_sum,hessian_sum,reg_lambda?}`, `split_gain {...,reg_lambda?,gamma?}`, `config_kwargs {num_class,config?}` (classifier construction is optional-dep, kwargs only).
