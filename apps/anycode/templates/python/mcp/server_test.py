from datetime import date, timedelta

import pytest
from mcp.server.mcpserver.exceptions import ToolError

from server import add, days_until


def test_add():
    assert add(2, 3.5) == 5.5


def test_days_until():
    assert days_until(date.today() + timedelta(days=3)) == "3 days"


def test_past_day():
    with pytest.raises(ToolError):
        days_until(date.today() - timedelta(days=1))
