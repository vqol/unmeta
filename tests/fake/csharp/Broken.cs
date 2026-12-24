// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Broken : Exception
{
    string why; // 0x10
    int a; // 0x18
    int b; // 0x1c
    int c; // 0x20
    int d; // 0x24

    public Broken(string why)
    {
        this.why = why;
    }

    public static void Fail(string why)
    {
        throw new Broken(why);
    }

    public static int Need(Coin c)
    {
        if (c != null) {
            return c.Worth;
        }
        throw new Broken("boss");
    }

    public Type39 Method111(Type1<T, T> param201)
    {
        // not all c# yet: leftovers from the machine code
        Type39 type39;
        type39.high = 0;
        type39.low = (int)this * 114;
        type39._8_8_ = param201;
        return type39;
    }
}
