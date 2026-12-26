# Where the function around this address begins. GDB 13 has a new object for a
# function with every question, so these cannot be compared.
def anyos_begin(pc):
    block = gdb.block_for_pc(pc) if pc else None
    while block and not block.function:
        block = block.superblock
    return block.start if block else None


# Sets the place where the program goes on. Only within its function: the stack
# of another one would not fit.
def anyos_jump(place):
    here = anyos_begin(gdb.selected_frame().pc())
    for found in gdb.decode_line(place)[1] or ():
        if here is not None and anyos_begin(found.pc) == here:
            gdb.execute("with language c -- set var $pc = %d" % found.pc)
            return
    raise gdb.GdbError("anyos-jump")
