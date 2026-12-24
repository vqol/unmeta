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

    public static int[] Numbers()
    {
        return new int[] { -478700656, -2119232183, 535203586 };
    }
}
