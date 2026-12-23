// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Bag : Type0<T, T>
{
    int[] coins; // 0x10
    Enemy[] enemies; // 0x18
    Player owner; // 0x20
    int left; // 0x28
    bool open; // 0x2c

    public int Find(int want)
    {
        for (int i = 0; i < coins.Length; i++) {
            if (coins[i] == want) {
                return i;
            }
        }
        return -1;
    }

    public void Fill(int with)
    {
        for (int i = 0; i < coins.Length; i++) {
            coins[i] = with;
        }
    }

    public int Digits(int n)
    {
        int num = 0;
        while (n > 0) {
            num++;
            n /= 10;
        }
        return num;
    }

    public void HitAll(int power)
    {
        foreach (Enemy enemy in enemies) {
            enemy.Hit(power);
        }
    }
}
