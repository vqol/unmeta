// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Enemy : Type0<T, T>
{
    int armor; // 0x10
    int hits; // 0x14
    Player owner; // 0x18
    Stats stats; // 0x20
    float x; // 0x34

    public int Hit(int damage)
    {
        int num = armor;
        if (damage > num) {
            owner.TakeDamage(damage - num);
            num = armor;
            hits++;
        }
        return num;
    }

    public string Title(int n)
    {
        string text = "the \"big\" boss";
        if (n < 10) {
            text = "boss";
        }
        return text;
    }

    public void Move(float by)
    {
        x += by * 0.5f;
        Counter.count++;
    }

    public int Power(int n)
    {
        return n + stats.dex * stats.str;
    }
}
