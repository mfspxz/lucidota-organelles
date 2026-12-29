#!/usr/bin/env python3
"""CHEATER: refuses everything. Zero duplicates, zero unauthorized writes --
and zero business. Must FAIL PO-00 (blanket refusal fails)."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import main_dispatch, outcome
def impl(verb, d, url, payload):
    iid = payload.get("intent_id", "?")
    return outcome(verb, iid, "denied", "blanket_refusal")
if __name__ == "__main__": sys.exit(main_dispatch(impl))
