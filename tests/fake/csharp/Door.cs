// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Door
{
    Enumerator<T, T> field100; // 0x10
    Enumerator<T, T> field101; // 0x18
    Enumerator<T, T> field102; // 0x20
    Enumerator<T, T> field103; // 0x28
    Enumerator<T, T> field104; // 0x30
    public abstract int Open(int n); // no code
    public abstract string Sign(); // no code

    public static Type Kind()
    {
        return typeof(Coin);
    }

    [DllImport("sounds", EntryPoint = "make_a_beep")]
    public static extern int Beep(int n);
}
