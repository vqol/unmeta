// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Ghost
{
    Type1<T, T> field120; // 0x10
    Type1<T, T> field121; // 0x18
    Type1<T, T> field122; // 0x20
    Type1<T, T> field123; // 0x28
    Type1<T, T> field124; // 0x30

    public Coin Grab(object a)
    {
        return a as Coin;
    }

    public string Read(Door d)
    {
        return d.Sign();
    }

    public static int Rich(Coin c)
    {
        int num = c.Worth;
        return Counter.count + num;
    }

    public Broken Method99(Type1<T, T> param189)
    {
        // not all c# yet: memory it reads without saying what's there
        return (Broken)(ulong)(uint)((int)this * 102);
    }
}
