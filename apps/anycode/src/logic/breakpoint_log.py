# Breakpoints that write a message instead of stopping. GDB calls the function
# as the condition of the breakpoint. It never holds, so steps go on undisturbed.
import re


def anyos_text(expression):
    try:
        value = gdb.parse_and_eval(expression)
        kind = value.type.strip_typedefs()
        if kind.code == gdb.TYPE_CODE_PTR and kind.target().strip_typedefs().sizeof == 1:
            try:
                return value.string(length=-1)
            except gdb.error:
                pass
        return value.format_string()
    except Exception as problem:
        return "<%s>" % problem


class AnyosLog(gdb.Function):
    def __init__(self):
        super().__init__("anyos_log")
        self.known = {}

    def add(self, number, first, condition, message):
        self.known[number] = [first, bytes.fromhex(condition).decode(), bytes.fromhex(message).decode()]

    def invoke(self, number):
        entry = self.known[int(number)]
        try:
            if entry[1] and not bool(gdb.parse_and_eval(entry[1])):
                return 0
            entry[0] -= 1
            if entry[0] <= 0:
                text = re.sub(r"\{([^{}]+)\}", lambda m: anyos_text(m.group(1)), entry[2])
                gdb.write("anyos-log:" + text + "\n")
        except Exception as problem:
            gdb.write("anyos-log:<%s>\n" % problem)
        return 0


anyos_log = AnyosLog()
