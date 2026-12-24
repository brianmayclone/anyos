namespace @NAMESPACE@;

public static class Average
{
    /// <summary>The average of the values, or 0 if there are none.</summary>
    public static double Of(IReadOnlyCollection<double> values)
    {
        double sum = 0;
        foreach (var value in values)
        {
            sum += value;
        }
        return values.Count == 0 ? 0 : sum / values.Count;
    }
}
