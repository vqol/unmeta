// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public struct Map
{
    int low; // 0x10
    int high; // 0x14
    Player whole; // 0x10
    int after; // 0x18
    float small; // 0x10

    public static Spot Where(int n)
    {
        Spot spot;
        spot.x = (float)n;
        spot.y = (float)(n * 2);
        spot.z = 1.0f;
        return spot;
    }

    public static float High(int n)
    {
        Spot spot = Where(n);
        Spot spot2 = Where(n + 1);
        return spot.y - spot2.y;
    }

    public static Spot Between(int n)
    {
        Spot spot = Where(n);
        Spot spot2 = Where(n + 1);
        Spot spot3;
        spot3.x = (spot2.x - spot.x) * 0.5f + spot.x;
        spot3.y = (spot2.y - spot.y) * 0.5f + spot.y;
        spot3.z = 1.0f;
        return spot3;
    }

    public static Spot Next(int n)
    {
        return Where(n + 3);
    }
}
