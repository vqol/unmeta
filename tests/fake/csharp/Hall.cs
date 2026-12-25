// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Hall
{
    Pressed pressed; // 0x10
    Door door; // 0x18
    ILock key; // 0x20
    Coin coin; // 0x28
    object any; // 0x30

    public void add_OnPress(Pressed value)
    {
        Pressed a = this.pressed;
        Delegate delegate;
        bool flag;
        Pressed pressed;
        Pressed pressed2;
        do {
            delegate = Delegate.Combine((Delegate)a, (Delegate)value);
            pressed = (Pressed)delegate;
            pressed2 = Interlocked.CompareExchange(ref this.pressed, pressed, a);
            flag = pressed2 != a;
            a = pressed2;
        } while (flag);
    }

    public int Enter(int n)
    {
        Door door = this.door;
        int num = door.Open(n);
        return num + 1;
    }

    public bool Leave(int n)
    {
        ILock iLock = key;
        iLock.Turn(n);
        iLock = key;
        return iLock.Shut();
    }

    public void Listen(Player p)
    {
        pressed = new Pressed(p.Attack);
        Pressed<int> thing = new Pressed<int>(p.Attack);
        any = thing;
        Exception.Failed -= pressed;
    }
}
