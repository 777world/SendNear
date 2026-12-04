using System;
using System.IO;
using SendNear.Preview;
var e=new TransferEstimate(); string previous="";int count=0;
foreach(string line in File.ReadAllLines(args[0]).Skip(1)){
    if(string.IsNullOrWhiteSpace(line))continue;
    var r=line.Split(',');
    if(previous!=r[0]){e.Reset();previous=r[0];}
    var s=e.Update(ulong.Parse(r[1]),ulong.Parse(r[2]),ulong.Parse(r[3]),long.Parse(r[4]));
    if(s.Status.ToString().ToUpperInvariant()!=r[5]||s.Seconds!=ulong.Parse(r[6]))
        throw new Exception(line+" actual "+s.Status+" "+s.Seconds);
    count++;
}
if(TransferEstimate.Duration(3661)!="1:01:01"||TransferEstimate.Duration(61)!="1:01")throw new Exception("Duration");
Console.WriteLine($"PASS Windows estimator {count} common vectors + duration formatting");
