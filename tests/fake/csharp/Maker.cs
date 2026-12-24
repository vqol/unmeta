// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Maker
{
    int state; // 0x10
    string who; // 0x18
    Player owner; // 0x20
    Coin next; // 0x28
    int left; // 0x30

    public static Maker Make(string who)
    {
        Maker maker = new Maker();
        maker.state = 0;
        maker.who = who;
        return maker;
    }

    public void Pay(int n)
    {
        owner.TakeDamage(n);
        next.Worth = n;
    }

    public static void Count(int n)
    {
        Counter.count += n;
        Counter.count++;
        Counter.count *= n;
    }

    public Maker()
    {
    }
}
