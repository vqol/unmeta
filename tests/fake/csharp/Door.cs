// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Door
{
    Type1<T, T> field100; // 0x10
    Type1<T, T> field101; // 0x18
    Type1<T, T> field102; // 0x20
    Type1<T, T> field103; // 0x28
    Type1<T, T> field104; // 0x30
    public abstract int Open(int n); // no code
    public abstract string Sign(); // no code

    public static Type Kind()
    {
        return typeof(Coin);
    }

    public Type11 Method83(Type1<T, T> param166, Type1<T, T> param167)
    {
        // not all c# yet: memory it reads without saying what's there
        return (Type11)(ulong)(uint)((int)this * 86);
    }
}
