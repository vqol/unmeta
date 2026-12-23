// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Coin
{
    int worth; // 0x10
    Coin next; // 0x18
    bool <Rare>k__BackingField; // 0x20
    int[] marks; // 0x28
    float weight = 1.5f; // 0x30

    public Coin(int worth)
    {
        this.worth = worth;
    }

    public int get_Worth()
    {
        return worth * 2;
    }

    public void set_Worth(int value)
    {
        worth = value + 1;
    }

    public bool get_Rare()
    {
        return <Rare>k__BackingField;
    }
}
