"""Exercise the system MCP provider on a private desktop image."""
import argparse
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import options, desktop
from compat.run import check

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/test-mcp")
    parser.add_argument("--low-memory", action="store_true")
    args = parser.parse_args()
    with desktop(args, memory_mib=1024 if args.low_memory else 3072) as (guest, _):
        guest.command("contactmcpd", expected_status=1)
        result = guest.command("ai selftest --registry-low" if args.low_memory else "ai selftest --registry", 110)
        check(b"ai: PASS registry discovery" in result, "Contacts not discovered")
        before, after = result.split(b"ai: PASS registry discovery", 1)
        check(b"contactmcpd" not in before, "discovery started a provider")
        check(b"contactmcpd" in after, "no adapter started")
        check(b"ai: PASS registry dispatch" in after, "Contacts dispatch failed")
        marker = b"low-memory MCP without model" if args.low_memory else b"managed LibInfer request"
        check(marker in after, "unexpected model policy")
        if args.low_memory:
            check(result.count(b"spawn: '/System/bin/ai'") == 2, "model worker should not start")
        print("PASS private provider, metadata discovery and on-demand lookup")

if __name__ == "__main__":
    main()
