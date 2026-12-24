using @NAMESPACE@;

double[] values = [3, 4, 8];

foreach (var value in values)
{
    Console.WriteLine($"Value: {value}");
}

Console.WriteLine($"Average: {Average.Of(values)}");
