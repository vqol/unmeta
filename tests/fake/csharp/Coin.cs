// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Coin
{
    int worth; // 0x10
    Coin next; // 0x18
    int[] marks; // 0x28
    float weight = 1.5f; // 0x30

    public Coin(int worth)
    {
        this.worth = worth;
    }

    public int Worth
    {
        get // 0xa608
        {
            return worth * 2;
        }
        set // 0xa614
        {
            worth = value + 1;
        }
    }

    public bool Rare { get; }
}
