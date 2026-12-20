// SPDX-License-Identifier: MIT
// Mesa vtest v0 byte transport. Match libs/libwxeui/src/virgl.rs.
struct ring {
   volatile uint32_t head, tail;
   unsigned char bytes[1048576];
};
static struct transport {
   volatile uint32_t status;
   struct ring send, recv;
} *pipe_state;

static bool wxe_pipe_open(void)
{
   typedef struct transport *(*Open)(void);
   Open open = (Open)GetProcAddress(GetModuleHandleA("user32.dll"), "WxeVirglOpen");
   if (pipe_state || !open)
      return false;
   pipe_state = open();
   return pipe_state && __atomic_load_n(&pipe_state->status, __ATOMIC_ACQUIRE) == 2;
}

static int xfer(bool sending, void *buf, int size)
{
   struct ring *r = sending ? &pipe_state->send : &pipe_state->recv;
   unsigned done = 0;
   DWORD stalled = 0;
   unsigned spins = 0;
   if (size < 0)
      return -1;
   while (done < (unsigned)size) {
      unsigned h = __atomic_load_n(&r->head, __ATOMIC_ACQUIRE);
      unsigned t = __atomic_load_n(&r->tail, __ATOMIC_ACQUIRE);
      if (__atomic_load_n(&pipe_state->status, __ATOMIC_ACQUIRE) != 2 || h - t > sizeof(r->bytes))
         return -1;
      unsigned pos = (sending ? h : t) & (sizeof(r->bytes) - 1);
      unsigned n = sending ? sizeof(r->bytes) - (h - t) : h - t;
      n = MIN2(n, sizeof(r->bytes) - pos);
      n = MIN2(n, size - done);
      if (!n) {
         // The producer often publishes the next chunk on a second CPU
         // while this thread reads the previous one. Bound the short
         // handoff spin, then yield and enforce the usual stall timeout.
         if (!sending && spins++ < 250) {
            __builtin_ia32_pause();
            continue;
         }
         spins = 0;
         DWORD now = GetTickCount();
         if (!stalled)
            stalled = now;
         if (now - stalled > 10000)
            return -1;
         Sleep(0);
         continue;
      }
      stalled = 0;
      spins = 0;
      if (sending) {
         memcpy(&r->bytes[pos], (char *)buf + done, n);
         __atomic_store_n(&r->head, h + n, __ATOMIC_RELEASE);
      } else {
         // Return space as each chunk is consumed, including when a full
         // display target is received in a single virgl_block_read call.
         n = MIN2(n, 64 * 1024);
         memcpy((char *)buf + done, &r->bytes[pos], n);
         __atomic_store_n(&r->tail, t + n, __ATOMIC_RELEASE);
      }
      done += n;
   }
   return size;
}
static int virgl_block_write(int fd, void *buf, int size) { return xfer(true, buf, size); }
static int virgl_block_read(int fd, void *buf, int size)
{
   int n = xfer(false, buf, size);
   // Vtest requires complete replies and cannot recover a lost context.
   // Preserve the upstream fatal read behavior on disconnect or timeout.
   if (n < 0)
      abort();
   return n;
}
