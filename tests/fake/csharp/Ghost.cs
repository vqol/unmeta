// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Ghost
{
    object last; // 0x10
    object any; // 0x18
    int two; // 0x20
    int three; // 0x24
    int four; // 0x28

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

    public void Keep(Purse p)
    {
        Coin[] list = p.coins;
        Coin coin = p.best;
        list[1] = coin;
        int num = p.full;
        object thing = (object)(Shade)num;
        last = thing;
        int num2 = p.empty;
        thing = (object)num2;
        any = thing;
    }
}
