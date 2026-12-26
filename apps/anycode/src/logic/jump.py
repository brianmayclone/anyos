# Sets the place where the program goes on. Only within its function: the stack
# of another one would not fit.
def anyos_jump(place):
    here = gdb.selected_frame().function()
    for found in gdb.decode_line(place)[1] or ():
        block = gdb.block_for_pc(found.pc) if found.pc else None
        while block and not block.function:
            block = block.superblock
        if here and block and block.function == here:
            gdb.execute("with language c -- set var $pc = %d" % found.pc)
            return
    raise gdb.GdbError("anyos-jump")
