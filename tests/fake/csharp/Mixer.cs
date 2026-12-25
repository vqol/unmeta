// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Mixer
{
    Enumerator<T, T> field140; // 0x10
    Enumerator<T, T> field141; // 0x18
    Enumerator<T, T> field142; // 0x20
    Enumerator<T, T> field143; // 0x28
    Enumerator<T, T> field144; // 0x30

    public static Coin Mix(Coin c)
    {
        return Tools.Pick<Coin>(c);
    }

    public static int Sum(int n)
    {
        int num = Tools.Pick<int>(n);
        return num + 1;
    }

    public static string Name(int n)
    {
        Type0<int, string> thing = new Type0<int, string>();
        thing.Put(n);
        return thing.Get(3);
    }

    public static Coin Checked(Coin c)
    {
        if (c == null) {
            throw new NullReferenceException();
        }
        return Counter.Same(c);
    }
}
