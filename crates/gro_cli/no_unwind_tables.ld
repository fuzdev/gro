/* Leaves out of the binary the tables that say how to unwind its stack, and
   what each function cleans up as it is unwound. The release `fgro` unwinds
   nothing: it aborts on a panic and catches no C++ exception, and V8 walks JS
   frames by their frame pointers. What it loses is a report's list of native
   addresses, V8's "C stack trace" when it runs out of memory among them, which
   then holds one. `INSERT` adds this to the linker's own layout rather than
   replacing it. */
SECTIONS
{
  /DISCARD/ :
  {
    *(.eh_frame) *(.eh_frame.*)
    *(.gcc_except_table) *(.gcc_except_table.*)
  }
}
INSERT AFTER .text;
