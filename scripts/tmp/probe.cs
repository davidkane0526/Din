using System; using System.Collections.Generic; using System.Diagnostics; using System.Runtime.InteropServices; using System.Threading;
public struct RC { public int L, T, R, B; }
[StructLayout(LayoutKind.Sequential)] public struct BIH { public int size, w, h; public short planes, bpp; public int comp, img, x, y, used, imp; }
public class Shot { public long Ms; public byte[] Px; }
public static class Probe {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RC r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr h);
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr h, ref BIH b, uint u, out IntPtr bits, IntPtr s, uint o);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr d, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint r);
  public const int W = 1024, H = 768;
  static IntPtr scr, mem, bits;
  public static void Init() {
    SetProcessDPIAware(); scr = GetDC(IntPtr.Zero); mem = CreateCompatibleDC(scr);
    var b = new BIH { size = 40, w = W, h = -H, planes = 1, bpp = 32 };
    SelectObject(mem, CreateDIBSection(mem, ref b, 0, out bits, IntPtr.Zero, 0));
  }
  public static byte[] Grab() { BitBlt(mem, 0, 0, W, H, scr, 0, 0, 0x40CC0020); var p = new byte[W * H * 4]; Marshal.Copy(bits, p, 0, p.Length); return p; }
  public static List<Shot> Film(IntPtr ctl, int cmd, int ms) {
    var list = new List<Shot>(); var t = Stopwatch.StartNew();
    PostMessageW(ctl, 0x111, (IntPtr)cmd, IntPtr.Zero);
    while (t.ElapsedMilliseconds < ms) { var at = t.ElapsedMilliseconds; list.Add(new Shot { Ms = at, Px = Grab() }); Thread.Sleep(1); }
    return list;
  }
  // 窗口矩形里（内缩 12 像素，避开阴影）与 b 明显不同的像素比例，千分比。
  public static int Diff(byte[] a, byte[] b, RC r) {
    long n = 0, d = 0;
    for (int y = Math.Max(0, r.T + 12); y < Math.Min(H, r.B - 12); y += 2) for (int x = Math.Max(0, r.L + 12); x < Math.Min(W, r.R - 12); x += 2) {
      int i = (y * W + x) * 4; n++;
      if (Math.Abs(a[i] - b[i]) + Math.Abs(a[i + 1] - b[i + 1]) + Math.Abs(a[i + 2] - b[i + 2]) > 24) d++;
    }
    return n == 0 ? -1 : (int)(d * 1000 / n);
  }
}
