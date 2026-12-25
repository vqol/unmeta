// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Tools : Type0<int, string>
{
    Type0<int, string> pairs; // 0x30
    Enumerator<T, T> field126; // 0x38
    Enumerator<T, T> field127; // 0x40
    Enumerator<T, T> field128; // 0x48
    Enumerator<T, T> field129; // 0x50
    public static T Pick<T>(T a); // no code

    public static int After<T>(object a)
    {
        int num = (int)a;
        return num + 1;
    }

    public int Room(int n)
    {
        foreach (string text in pairs) {
            int num = After(text);
            n += num;
        }
        return pairs._size + n + first;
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
