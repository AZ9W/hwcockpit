// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A measurement, not part of what HardwareCockpit ships; `scripts\measure.ps1` runs
// it. When a thread bound to one processor has to wait for seconds: what was
// that processor doing, and which threads were busy? Three things on one
// clock, written out raw so that they can be read against one another
// afterwards:
//   slow.csv  - bindings of a time-critical thread to one processor that
//               took longer than `slowMs` (at_ms, waited_ms, processor)
//   lp.csv    - every 100 ms and per processor, what it spent the stretch
//               on, in ms: idle, kernel (without idle, DPC and interrupt),
//               user, DPC, interrupt; and whether it is parked
//   busy.csv  - four times a second, every thread that used at least 5 % of
//               the stretch since the reading before: process, thread,
//               priority at the reading, base priority, kernel and user ms,
//               state; the idle threads included (pid 0)
//   reads.csv - when each reading of the thread list began and how long the
//               call itself took
// No driver, no elevation.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class Stalls
{
    [StructLayout(LayoutKind.Sequential)]
    struct GROUP_AFFINITY { public UIntPtr Mask; public ushort Group; public ushort R0, R1, R2; }

    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentThread();
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetThreadPriority(IntPtr thread, int priority);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetThreadGroupAffinity(IntPtr thread, ref GROUP_AFFINITY wanted, out GROUP_AFFINITY previous);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetLogicalProcessorInformationEx(int relationship, IntPtr buffer, ref uint length);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetSystemCpuSetInformation(IntPtr buffer, uint length, out uint returned, IntPtr process, uint flags);
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int cls, IntPtr buffer, uint length, out uint returned);

    struct Seen { public long Kernel, User; }

    static List<Tuple<int, GROUP_AFFINITY>> Cores()
    {
        var cores = new List<Tuple<int, GROUP_AFFINITY>>();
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
                    int groups = at + 8 + 1 + 1 + 20 + 2;
                    ulong mask = (ulong)Marshal.ReadInt64(buffer, groups);
                    ushort group = (ushort)Marshal.ReadInt16(buffer, groups + 8);
                    int bit = 0; while (bit < 64 && (mask & (1UL << bit)) == 0) bit++;
                    if (bit < 64) cores.Add(Tuple.Create(bit, new GROUP_AFFINITY { Mask = (UIntPtr)(1UL << bit), Group = group }));
                }
                at += size;
            }
        }
        finally { Marshal.FreeHGlobal(buffer); }
        return cores;
    }

    public static string Run(string folder, int maxSeconds, int slowMs)
    {
        var inv = CultureInfo.InvariantCulture;
        var cores = Cores();
        int processors = Environment.ProcessorCount;
        var clock = Stopwatch.StartNew();
        var stop = new ManualResetEventSlim(false);
        var slow = new StringBuilder("at_ms,waited_ms,processor\n");
        var lp = new StringBuilder("at_ms,span_ms,processor,idle_ms,kernel_ms,user_ms,dpc_ms,interrupt_ms,parked\n");
        var busy = new StringBuilder("from_ms,to_ms,pid,tid,process,priority,base,kernel_ms,user_ms,state,own\n");
        var reads = new StringBuilder("began_ms,call_ms,threads\n");
        var own = new HashSet<long>();
        int slowCount = 0; double slowLongest = 0;

        var binder = new Thread(() =>
        {
            SetThreadPriority(GetCurrentThread(), 15);
            lock (own) own.Add(GetCurrentThreadId());
            var one = new Stopwatch(); var whole = new Stopwatch();
            while (!stop.IsSet)
            {
                whole.Restart();
                foreach (var core in cores)
                {
                    var wanted = core.Item2; GROUP_AFFINITY before, ignored;
                    double at = clock.Elapsed.TotalMilliseconds;
                    one.Restart();
                    bool bound = SetThreadGroupAffinity(GetCurrentThread(), ref wanted, out before);
                    double there = one.Elapsed.TotalMilliseconds;
                    if (there > slowMs)
                    {
                        slow.Append(at.ToString("F0", inv)).Append(',').Append(there.ToString("F0", inv)).Append(',').Append(core.Item1).Append('\n');
                        slowCount++; slowLongest = Math.Max(slowLongest, there);
                    }
                    if (bound) SetThreadGroupAffinity(GetCurrentThread(), ref before, out ignored);
                }
                stop.Wait(Math.Max(0, 1000 - (int)whole.ElapsedMilliseconds));
            }
        });
        binder.IsBackground = true; binder.Start();

        var perProcessor = new Thread(() =>
        {
            SetThreadPriority(GetCurrentThread(), 15);
            lock (own) own.Add(GetCurrentThreadId());
            IntPtr times = Marshal.AllocHGlobal(processors * 48);
            IntPtr sets = Marshal.AllocHGlobal(64 * 1024);
            long[] idle = new long[processors], kernel = new long[processors], user = new long[processors], dpc = new long[processors], intr = new long[processors];
            bool[] parked = new bool[processors];
            double last = -1;
            while (!stop.IsSet)
            {
                uint returned;
                NtQuerySystemInformation(8, times, (uint)(processors * 48), out returned);
                double now = clock.Elapsed.TotalMilliseconds;
                if (GetSystemCpuSetInformation(sets, 64 * 1024, out returned, IntPtr.Zero, 0))
                {
                    int at = 0;
                    while (at + 32 <= returned)
                    {
                        int size = Marshal.ReadInt32(sets, at);
                        if (size == 0) break;
                        int processor = Marshal.ReadByte(sets, at + 14);
                        if (processor < processors) parked[processor] = (Marshal.ReadByte(sets, at + 19) & 1) != 0;
                        at += size;
                    }
                }
                for (int p = 0; p < processors; p++)
                {
                    int at = p * 48;
                    long i = Marshal.ReadInt64(times, at), k = Marshal.ReadInt64(times, at + 8), u = Marshal.ReadInt64(times, at + 16), d = Marshal.ReadInt64(times, at + 24), n = Marshal.ReadInt64(times, at + 32);
                    if (last >= 0)
                    {
                        double di = (i - idle[p]) / 1e4, dd = (d - dpc[p]) / 1e4, dn = (n - intr[p]) / 1e4;
                        double dk = (k - kernel[p]) / 1e4 - di - dd - dn, du = (u - user[p]) / 1e4;
                        lp.Append(now.ToString("F0", inv)).Append(',').Append((now - last).ToString("F0", inv)).Append(',').Append(p).Append(',')
                          .Append(di.ToString("F1", inv)).Append(',').Append(dk.ToString("F1", inv)).Append(',').Append(du.ToString("F1", inv)).Append(',')
                          .Append(dd.ToString("F1", inv)).Append(',').Append(dn.ToString("F1", inv)).Append(',').Append(parked[p] ? 1 : 0).Append('\n');
                    }
                    idle[p] = i; kernel[p] = k; user[p] = u; dpc[p] = d; intr[p] = n;
                }
                last = now;
                stop.Wait(100);
            }
        });
        perProcessor.IsBackground = true; perProcessor.Start();

        var perThread = new Thread(() =>
        {
            SetThreadPriority(GetCurrentThread(), 15);
            lock (own) own.Add(GetCurrentThreadId());
            int size = 8 * 1024 * 1024;
            IntPtr buffer = Marshal.AllocHGlobal(size);
            var before = new Dictionary<long, Seen>();
            var names = new Dictionary<long, string>();
            double last = -1;
            var call = new Stopwatch();
            while (!stop.IsSet)
            {
                uint returned;
                double began = clock.Elapsed.TotalMilliseconds;
                call.Restart();
                int status = NtQuerySystemInformation(5, buffer, (uint)size, out returned);
                double took = call.Elapsed.TotalMilliseconds;
                double now = clock.Elapsed.TotalMilliseconds;
                if (status != 0)
                {
                    if (returned > size) { Marshal.FreeHGlobal(buffer); size = (int)returned + 1024 * 1024; buffer = Marshal.AllocHGlobal(size); }
                    continue;
                }
                var after = new Dictionary<long, Seen>();
                int at = 0; int count = 0;
                while (true)
                {
                    int next = Marshal.ReadInt32(buffer, at);
                    int threads = Marshal.ReadInt32(buffer, at + 4);
                    long pid = Marshal.ReadInt64(buffer, at + 0x50);
                    string name;
                    if (!names.TryGetValue(pid, out name))
                    {
                        int length = Marshal.ReadInt16(buffer, at + 0x38);
                        IntPtr text = Marshal.ReadIntPtr(buffer, at + 0x40);
                        name = pid == 0 ? "Idle" : (text == IntPtr.Zero ? "pid" + pid : Marshal.PtrToStringUni(text, length / 2));
                        names[pid] = name;
                    }
                    for (int t = 0; t < threads; t++)
                    {
                        int one = at + 0x100 + t * 0x50;
                        long kernel = Marshal.ReadInt64(buffer, one);
                        long user = Marshal.ReadInt64(buffer, one + 8);
                        long tid = Marshal.ReadInt64(buffer, one + 48);
                        // The idle threads all carry the thread number 0: told apart by their place.
                        long key = pid == 0 ? -1 - t : tid;
                        count++;
                        after[key] = new Seen { Kernel = kernel, User = user };
                        Seen was;
                        if (last >= 0 && before.TryGetValue(key, out was))
                        {
                            long dk = kernel - was.Kernel, du = user - was.User;
                            double span = (now - last) * 10000.0;
                            if (dk + du >= span / 20)
                            {
                                bool mine; lock (own) mine = own.Contains(tid);
                                busy.Append(last.ToString("F0", inv)).Append(',').Append(now.ToString("F0", inv)).Append(',').Append(pid).Append(',').Append(key).Append(',')
                                    .Append(name).Append(',').Append(Marshal.ReadInt32(buffer, one + 56)).Append(',').Append(Marshal.ReadInt32(buffer, one + 60)).Append(',')
                                    .Append((dk / 1e4).ToString("F1", inv)).Append(',').Append((du / 1e4).ToString("F1", inv)).Append(',').Append(Marshal.ReadInt32(buffer, one + 68)).Append(',').Append(mine ? 1 : 0).Append('\n');
                            }
                        }
                    }
                    if (next == 0) break;
                    at += next;
                }
                reads.Append(began.ToString("F0", inv)).Append(',').Append(took.ToString("F0", inv)).Append(',').Append(count).Append('\n');
                before = after; last = now;
                stop.Wait(250);
            }
            Marshal.FreeHGlobal(buffer);
        });
        perThread.IsBackground = true; perThread.Start();

        while (clock.Elapsed.TotalSeconds < maxSeconds && !File.Exists(Path.Combine(folder, "stop.flag"))) Thread.Sleep(500);
        stop.Set(); binder.Join(20000); perProcessor.Join(20000); perThread.Join(20000);

        File.WriteAllText(Path.Combine(folder, "slow.csv"), slow.ToString());
        File.WriteAllText(Path.Combine(folder, "lp.csv"), lp.ToString());
        File.WriteAllText(Path.Combine(folder, "busy.csv"), busy.ToString());
        File.WriteAllText(Path.Combine(folder, "reads.csv"), reads.ToString());
        return string.Format(inv, "ran {0:F0} s; {1} cores; slow bindings {2}, longest {3:F0} ms; files written to {4}", clock.Elapsed.TotalSeconds, cores.Count, slowCount, slowLongest, folder);
    }
}
