// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Exception
{
    static int field131; // 0x8
    static int field132; // 0xc
    static int field133; // 0x10
    static int field134; // 0x14

    public static event Pressed Failed;

    public static int Level(int n)
    {
        return n + 3;
    }

    public static void Watch(Pressed p)
    {
        Failed += p;
    }
}
