// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Counter
{
    static int count; // 0x0
    Coin thing; // 0x10
    object any; // 0x18
    int size; // 0x20
    int more; // 0x24

    public static object Same(object a)
    {
        return a;
    }

    public void Put(object a)
    {
        any = a;
        object thing = Same(this.thing);
        this.thing = (Coin)thing;
    }

    public int Grow(int n)
    {
        int num = size + n;
        size = num;
        return num;
    }

    public void Swap(int n)
    {
        int num = size;
        size = more;
        more = num + n;
    }
}
