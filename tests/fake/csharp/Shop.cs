// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Shop : Type0<T, T>
{
    int[] coins; // 0x10
    Enemy[] enemies; // 0x18
    Player owner; // 0x20
    int left; // 0x28
    bool open; // 0x2c

    public int Weak(int most)
    {
        int num = 0;
        foreach (Enemy enemy in enemies) {
            if (enemy != null) {
                if (most < enemy.hits) {
                    return num;
                }
                num += enemy.armor;
            }
        }
        return num;
    }

    public void Rows(int n)
    {
        for (int i = 0; i < n; i++) {
            for (int j = 0; j < i; j++) {
                owner.TakeDamage(j);
            }
        }
    }

    public int Wait(int n)
    {
        do {
            n = owner.TakeDamage(n);
        } while (n > 5);
        return n;
    }

    public int Last(int want)
    {
        for (int i = coins.Length - 1; i >= 0; i--) {
            if (coins[i] == want) {
                return i;
            }
        }
        return -1;
    }
}
