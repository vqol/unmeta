// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Player : Type0<T, T>
{
    int health; // 0x10
    float speed; // 0x14
    string name; // 0x18
    Enemy target; // 0x20
    int[] scores; // 0x28

    public int TakeDamage(int amount)
    {
        int num = health - amount;
        num = Math.Max(num, 0);
        health = num;
        return num;
    }

    public void Attack(int power)
    {
        target.Hit(power * 2);
    }

    public int Total(int start)
    {
        foreach (int num in scores) {
            start += num;
        }
        return start;
    }

    public static bool IsAlive(Player p)
    {
        return p.health > 0;
    }
}
