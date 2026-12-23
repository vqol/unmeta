// put back together from the machine code. it does the same, but comments and the names of variables were gone
namespace Fake.Space;

public class Purse : Coin
{
    Coin[] coins; // 0x38
    Coin best; // 0x40
    string note = "boss"; // 0x48
    int full; // 0x50
    int empty; // 0x54

    public Purse(int size) : base(size)
    {
        coins = new Coin[size];
    }

    public void Add(int worth)
    {
        Coin coin = new Coin(worth);
        coin.Worth = 3;
        best = coin;
    }

    public int Both(Coin c)
    {
        int num = c.Worth;
        int num2 = get_Lucky(3);
        return num2 + num;
    }

    public int get_Lucky(int n)
    {
        return full * n;
    }
}
