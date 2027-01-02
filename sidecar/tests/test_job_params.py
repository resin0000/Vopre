"""Numbers in the parameters of a job."""

import pytest

from vopre_sidecar.api import _number
from vopre_sidecar.rpc import InvalidParams


@pytest.mark.parametrize("value", [None, "3dB", True, float("nan"), float("inf")])
def test_bad_numbers_are_invalid_params(value):
    with pytest.raises(InvalidParams):
        _number({"gpu_limit_pct": value}, "gpu_limit_pct", 100, int)


def test_numbers_and_defaults():
    assert _number({}, "gpu_limit_pct", 100, int) == 100
    assert _number({"mmo_backing_gain_db": -3}, "mmo_backing_gain_db", 0.0, float) == -3.0
