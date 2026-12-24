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

    public Shade Method101<T>(Type1<T, T> param191)
    {
        // not all c# yet: memory it reads without saying what's there
        return (Shade)(ulong)(uint)((int)this * 104);
    }

    public int Room(int n)
    {
        return pairs._size + n;
    }

    public Enemy Method103(Type1<T, T> param193)
    {
        // not all c# yet: memory it reads without saying what's there
        return (Enemy)(ulong)(uint)((int)this * 106);
    }
}
