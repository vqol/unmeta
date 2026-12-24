// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Tools
{
    Type0<int, string> pairs; // 0x10
    Type1<T, T> field126; // 0x18
    Type1<T, T> field127; // 0x20
    Type1<T, T> field128; // 0x28
    Type1<T, T> field129; // 0x30
    public static T Pick<T>(T a); // no code

    public static int After<T>(object a)
    {
        int num = (int)a;
        return num + 1;
    }

    public int Room(int n)
    {
        return pairs._size + n;
    }

    public static int Plain(object a)
    {
        if (a is int) {
            int num = (int)a;
            return num * 3;
        }
        return 7;
    }
}
