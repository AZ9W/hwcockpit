// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A measurement, not part of what HardwareCockpit ships; `scripts\measure.ps1` runs
// it. How long four small pieces of work take once a second, at three thread
// priorities at the same time, while the machine is busy (ADR-0141).
//
// No driver, no elevation. Each piece mirrors something a sampler thread of
// the service does:
//   wake  - a timed wait of one second; the result is how late it returned
//   sys   - NtQuerySystemInformation(SystemProcessorPerformanceInformation)
//   net   - GetIfTable2 + FreeMibTable
//   bind  - SetThreadGroupAffinity to the first thread of every core in
//           turn and back, with nothing read while standing there
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

public static class Priorities
{
    [StructLayout(LayoutKind.Sequential)]
    struct GROUP_AFFINITY { public UIntPtr Mask; public ushort Group; public ushort R0, R1, R2; }

    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentThread();
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetThreadPriority(IntPtr thread, int priority);
    [DllImport("kernel32.dll")] static extern int GetThreadPriority(IntPtr thread);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetThreadGroupAffinity(IntPtr thread, ref GROUP_AFFINITY wanted, out GROUP_AFFINITY previous);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetLogicalProcessorInformationEx(int relationship, IntPtr buffer, ref uint length);
    [DllImport("iphlpapi.dll")] static extern int GetIfTable2(out IntPtr table);
    [DllImport("iphlpapi.dll")] static extern void FreeMibTable(IntPtr table);
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int cls, IntPtr buffer, uint length, out uint returned);

    sealed class Series
    {
        public string Kind; public string Priority; public int Granted;
        public List<double> Ms = new List<double>();
    }

    static List<GROUP_AFFINITY> Cores()
    {
        var cores = new List<GROUP_AFFINITY>();
        uint length = 0;
        GetLogicalProcessorInformationEx(0, IntPtr.Zero, ref length);
        IntPtr buffer = Marshal.AllocHGlobal((int)length);
        try
        {
            if (!GetLogicalProcessorInformationEx(0, buffer, ref length)) return cores;
            int at = 0;
            while (at + 8 <= length)
            {
                int relationship = Marshal.ReadInt32(buffer, at);
                int size = Marshal.ReadInt32(buffer, at + 4);
                if (size == 0) break;
                if (relationship == 0)
                {
                    // PROCESSOR_RELATIONSHIP: flags, class, reserved[20], group count, groups.
                    int groups = at + 8 + 1 + 1 + 20 + 2;
                    ulong mask = (ulong)Marshal.ReadInt64(buffer, groups);
                    ushort group = (ushort)Marshal.ReadInt16(buffer, groups + 8);
                    int bit = 0; while (bit < 64 && (mask & (1UL << bit)) == 0) bit++;
                    if (bit < 64) cores.Add(new GROUP_AFFINITY { Mask = (UIntPtr)(1UL << bit), Group = group });
                }
                at += size;
            }
        }
        finally { Marshal.FreeHGlobal(buffer); }
        return cores;
    }

    public static string Run(string stopFile, int maxSeconds)
    {
        var cores = Cores();
        var all = new List<Series>();
        var threads = new List<Thread>();
        var stop = new ManualResetEventSlim(false);
        var priorities = new[] { Tuple.Create("normal", 0), Tuple.Create("above_normal", 1), Tuple.Create("highest", 2) };
        var kinds = new[] { "wake", "sys", "net", "bind" };

        foreach (var priority in priorities)
        foreach (var kind in kinds)
        {
            var series = new Series { Kind = kind, Priority = priority.Item1 };
            all.Add(series);
            int level = priority.Item2;
            string what = kind;
            var thread = new Thread(() =>
            {
                SetThreadPriority(GetCurrentThread(), level);
                series.Granted = GetThreadPriority(GetCurrentThread());
                IntPtr scratch = Marshal.AllocHGlobal(64 * 1024);
                var clock = new Stopwatch();
                while (!stop.IsSet)
                {
                    clock.Restart();
                    switch (what)
                    {
                        case "wake":
                            // The whole of this thread's pass is the wait; what is
                            // kept is how far past its second it came back.
                            stop.Wait(1000);
                            series.Ms.Add(clock.Elapsed.TotalMilliseconds - 1000.0);
                            continue;
                        case "sys":
                            uint returned;
                            NtQuerySystemInformation(8, scratch, 64 * 1024, out returned);
                            break;
                        case "net":
                            IntPtr table;
                            if (GetIfTable2(out table) == 0) FreeMibTable(table);
                            break;
                        case "bind":
                            foreach (var core in cores)
                            {
                                var wanted = core; GROUP_AFFINITY before, ignored;
                                if (SetThreadGroupAffinity(GetCurrentThread(), ref wanted, out before))
                                    SetThreadGroupAffinity(GetCurrentThread(), ref before, out ignored);
                            }
                            break;
                    }
                    series.Ms.Add(clock.Elapsed.TotalMilliseconds);
                    stop.Wait(Math.Max(0, 1000 - (int)clock.ElapsedMilliseconds));
                }
                Marshal.FreeHGlobal(scratch);
            });
            thread.IsBackground = true;
            threads.Add(thread);
            thread.Start();
        }

        var total = Stopwatch.StartNew();
        while (total.Elapsed.TotalSeconds < maxSeconds && !File.Exists(stopFile)) Thread.Sleep(500);
        stop.Set();
        foreach (var thread in threads) thread.Join(15000);

        var text = new System.Text.StringBuilder();
        text.AppendLine(string.Format("cores bound in a sweep: {0}; ran {1:F0} s", cores.Count, total.Elapsed.TotalSeconds));
        text.AppendLine("kind  priority      granted  passes  >100ms  >1s  >3s  median_ms  p95_ms   longest_ms");
        foreach (var series in all)
        {
            var sorted = new List<double>(series.Ms); sorted.Sort();
            if (sorted.Count == 0) { text.AppendLine(series.Kind + " " + series.Priority + " no passes"); continue; }
            Func<double, int> over = limit => sorted.FindAll(ms => ms > limit).Count;
            text.AppendLine(string.Format(System.Globalization.CultureInfo.InvariantCulture,
                "{0,-5} {1,-13} {2,-8} {3,-7} {4,-7} {5,-4} {6,-4} {7,-10:F2} {8,-8:F1} {9:F0}",
                series.Kind, series.Priority, series.Granted, sorted.Count, over(100), over(1000), over(3000),
                sorted[sorted.Count / 2], sorted[(int)(sorted.Count * 0.95)], sorted[sorted.Count - 1]));
        }
        return text.ToString();
    }
}
