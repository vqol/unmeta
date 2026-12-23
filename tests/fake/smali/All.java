// everything java can put in a .dex: every kind of value, switch, try and annotation. build.sh makes app.dex out of it
package a.b;
import java.lang.annotation.*;
import java.lang.invoke.*;
import java.util.*;
import java.util.function.*;
@Retention(RetentionPolicy.RUNTIME) @interface Ann { int i() default 3; String s() default "x"; long l() default 5L; byte b() default -1; short sh() default 300; char c() default 'q'; float f() default 1.5f; double d() default Double.NaN; boolean z() default true; Class<?> k() default int[].class; Kind e() default Kind.A; int[] arr() default {1,2,-70000}; Sub sub() default @Sub("in"); Sub[] subs() default {}; }
@Retention(RetentionPolicy.CLASS) @interface Sub { String value(); }
enum Kind { A, B { int z() { return 2; } }, C; int z() { return 1; } }
interface Def { default int q() { return 4; } static int w() { return 5; } }
@Ann(i = 9, s = "\u0000\n\"\\' \ud83d\ude00 \ud800 é", subs = {@Sub("1"), @Sub("2")}, f = Float.POSITIVE_INFINITY, d = -0.0)
public class All<T extends Comparable<T>> implements Def, Runnable {
  static final byte B = -5; static final short S = -300; static final char C = '\u1234'; static final char C2='\''; static final int I = Integer.MIN_VALUE; static final long L = Long.MIN_VALUE;
  static final float F = Float.NaN; static final double D = 1e300; static final float F2 = 1e-45f; static final boolean Z = true; static final String STR = "tab\t\"quote\" \u2028 \uffff"; static final String NUL = null; static int zero = 0; static int seven = 7;
  @Deprecated volatile int vol; transient Object tr; @Sub("f") protected List<Map<String, T>> gen;
  native int nat(int a, long b);
  synchronized void sy(@Sub("p") int a, @Ann String b) { synchronized (this) { vol++; } }
  int sw(int x) { switch (x) { case 1: return 5; case 2: return 6; case 3: return 7; case 4: return 1; default: return 0; } }
  int sw2(int x) { switch (x) { case -100000: return 5; case 2: return 6; case 300000: return 7; default: return 0; } }
  int swBoth(String s) { switch (s) { case "a": return 1; case "bb": return 2; default: return sw(3); } }
  static int[] ia = {1, 2, 3, -4, 5}; static long[] la = {1L << 40, -2, 3}; static byte[] ba = {1, 2, 3}; static char[] ca = {'a', 'b', 'c'}; static double[] da = {1.5, 2.5}; static float[] fa = {1f, -1f, 0f}; static short[] sa = {1, -2, 3};static boolean[] za={true,false,true};
  long tryit(String s, int... more) throws Exception { long r = 0; try { r = Long.parseLong(s); try { r += more[0]; } catch (ArrayIndexOutOfBoundsException | NullPointerException e) { r--; } finally { r *= 2; } } catch (NumberFormatException e) { String msg = e.getMessage(); System.out.println(msg); } finally { System.out.println(r); } return r; }
  Supplier<String> lam(String p) { return () -> p + tr; }
  Function<String, Integer> ref() { return Integer::parseInt; }
  Object poly(MethodHandle h) throws Throwable { return (String) h.invokeExact(3, "x", 4L); }
  void polyMany(MethodHandle h) throws Throwable { h.invoke(1, 2L, 3.0, "x", 4L, 5L, 6); }
  double maths(int a, long b, float c, double d) { int x = a * 7 + (a << 3) - (a >>> 2) ^ (a & 0xff) | (a % 5) / 3; x ^= 5; x = 9 - x; x = 9000 - x; x = ~x; x = -x; long y = b * x - (b >> 3) ^ ~b; y = -y; float z = c * y % 3; double w = d / z - 100.0; w = -w; return (byte) x + (short) y + (char) a + (int) z + (long) w + (b > y ? 1 : 0) + (c > z ? 1 : 0) + (d < w ? 1 : 0) + 0x7fffffffffffffffL + 65536 + 0x12340000 + 12345678; }
  static int many(int a, int b, int c, int d, int e, int f, int g, int h) { return many(b, c, d, e, f, g, h, a) + a; }
  String cat(int a, Object o) { return "a" + a + o + 'c'; }
  boolean inst(Object o) { return o instanceof All && ((All<?>) o).vol == 3 && int[][].class != null; }
  Object[] arr(int n) { Object[][] q = new Object[n][3]; q[0][1] = "s"; return q[0]; }
  public void run() { class Local {} new Local(); new Object() { int hi = seven; }.hashCode(); for (int i = 0; i < 10; i++) { if (i == 5) continue; String t = "" + i; System.out.println(t); } throw new IllegalStateException(); }
  static class In { private class Deep {} }
  void wide(){ long a=1,b=2,c=3,d=4,e=5,f=6,g=7,h=8,i=9; double z=a+b*c-d+e*f-g+h*i; int[] q={(int)a,(int)z,3}; System.out.println(z+q.length); assert z>3; float ff=0.1f; char cc='x'; cc++; short ss=(short)cc; System.out.println(ff*cc*ss); }
}
record Rec(int a, String b) {}
