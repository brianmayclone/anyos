"""An MCP server: assistants use the functions below as tools."""

from datetime import date

from mcp.server import MCPServer
from mcp.server.mcpserver.exceptions import ToolError

mcp = MCPServer("@TITLE@")


@mcp.tool()
def add(a: float, b: float) -> float:
    """Add two numbers."""
    return a + b


@mcp.tool()
def days_until(day: date) -> str:
    """Count the days until a date, for example 2027-01-01."""
    days = (day - date.today()).days
    if days < 0:
        raise ToolError("This day has passed")
    return f"{days} days"


if __name__ == "__main__":
    mcp.run()
