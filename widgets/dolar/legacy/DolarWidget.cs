// Cotizacion del dolar en la barra de tareas (fuente: https://dolarapi.com)
// Version compilada del widget. Compilar con build.ps1 (usa el csc de .NET Framework que trae Windows).
// C# 5: sin interpolacion de strings ni operador ?.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Net;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using Microsoft.Win32;

static class Native
{
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int idx);
    [DllImport("user32.dll")] public static extern int SetWindowLong(IntPtr h, int idx, int val);
    [DllImport("psapi.dll")] public static extern bool EmptyWorkingSet(IntPtr process);
}

public class DolarWidget
{
    const string Api = "https://dolarapi.com/v1/dolares";

    // casas que rotan en la barra / que aparecen en el detalle
    static readonly string[] RotKeys  = { "oficial", "blue", "bolsa" };
    static readonly string[] RotNames = { "Oficial", "Blue", "MEP" };
    static readonly string[] DetKeys  = { "oficial", "blue", "bolsa", "contadoconliqui", "cripto", "tarjeta" };
    static readonly string[] DetNames = { "Oficial", "Blue", "MEP", "CCL", "Cripto", "Tarjeta" };
    static readonly int[] RotateOptions  = { 3, 5, 10, 30 };   // segundos
    static readonly int[] RefreshOptions = { 1, 5, 15, 30 };   // minutos

    static readonly CultureInfo Ars = CultureInfo.GetCultureInfo("es-AR");
    static readonly FontFamily Segoe = new FontFamily("Segoe UI");

    public Window Bar;
    Window det;
    Border hover;
    StackPanel label, rotPanel, refPanel;
    TextBlock lCasa, lPrec, status;
    Grid table;
    DispatcherTimer tData, tRot, tTop;

    Dictionary<string, double[]> data = new Dictionary<string, double[]>(); // casa -> {compra, venta}
    int rotIdx;
    bool quitting, loading;

    // cierre del dia habil anterior (fuente: api.argentinadatos.com), para la tendencia
    const string HistApi = "https://api.argentinadatos.com/v1/cotizaciones/dolares/{0}/{1:yyyy}/{1:MM}/{1:dd}";
    Dictionary<string, double[]> prevClose = new Dictionary<string, double[]>(); // casa -> {venta, fecha OADate}
    DateTime prevFor = DateTime.MinValue;
    bool loadingPrev;

    string cfgPath;
    double barLeft = double.NaN, rotateSeconds = 4, refreshMinutes = 5;

    double screenW, screenH, barH;
    Rect work;
    Brush fgMain, fgSub, hoverBg, barUp, barDown;
    TextBlock lArrow;

    [STAThread]
    static void Main()
    {
        bool created;
        var mutex = new Mutex(true, "DolarWidget_SingleInstance", out created);
        if (!created) return;   // ya hay uno abierto

        ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
        // Dibujo por software: para un widget tan chico la GPU no aporta nada y
        // evita cargar los drivers de Direct3D en el proceso (ahorra bastante RAM)
        RenderOptions.ProcessRenderMode = RenderMode.SoftwareOnly;
        var app = new Application();
        app.ShutdownMode = ShutdownMode.OnMainWindowClose;
        var w = new DolarWidget();
        app.Run(w.Bar);
        GC.KeepAlive(mutex);
    }

    static SolidColorBrush B(string hex)
    {
        var b = (SolidColorBrush)new BrushConverter().ConvertFromString(hex);
        b.Freeze();
        return b;
    }

    static TextBlock Text(string text, double size, Brush fg)
    {
        var t = new TextBlock();
        t.Text = text; t.FontSize = size; t.FontFamily = Segoe; t.Foreground = fg;
        return t;
    }

    public DolarWidget()
    {
        cfgPath = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "config.json");
        LoadConfig();

        bool light = false;
        try { light = Equals(Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme", 0), 1); }
        catch { }
        fgMain  = B(light ? "#1B1B1B" : "#FFFFFF");
        fgSub   = B(light ? "#5F5F5F" : "#B8BCC4");
        hoverBg = B(light ? "#14000000" : "#1AFFFFFF");
        barUp   = B(light ? "#DC2626" : "#F87171");   // sube = rojo
        barDown = B(light ? "#16A34A" : "#4ADE80");   // baja = verde

        screenW = SystemParameters.PrimaryScreenWidth;
        screenH = SystemParameters.PrimaryScreenHeight;
        work    = SystemParameters.WorkArea;
        barH    = Math.Max(40, screenH - work.Bottom);   // alto de la barra de tareas (abajo)

        BuildBar();
        BuildDetail();

        tData = new DispatcherTimer();
        tData.Interval = TimeSpan.FromMinutes(refreshMinutes);
        tData.Tick += delegate { Update(); };

        tRot = new DispatcherTimer();
        tRot.Interval = TimeSpan.FromSeconds(rotateSeconds);
        tRot.Tick += delegate { rotIdx++; ShowRotation(); };

        // la barra de tareas tapa ventanas "topmost" al hacerle click: reafirmamos cada segundo
        tTop = new DispatcherTimer();
        tTop.Interval = TimeSpan.FromSeconds(1);
        tTop.Tick += delegate { OnTop(Bar); if (det.IsVisible) OnTop(det); };

        Bar.Loaded += delegate { Update(); tData.Start(); tRot.Start(); tTop.Start(); };
    }

    // ------------------------------------------------------------ barra
    void BuildBar()
    {
        Bar = new Window();
        Bar.Title = "Dolar";
        Bar.WindowStyle = WindowStyle.None;
        Bar.AllowsTransparency = true;
        Bar.Background = B("#01000000");     // casi transparente, pero recibe clicks
        Bar.ResizeMode = ResizeMode.NoResize;
        Bar.ShowInTaskbar = false;
        Bar.Topmost = true;
        Bar.Width = 106;
        Bar.Height = barH;
        Bar.Cursor = Cursors.Hand;
        Bar.WindowStartupLocation = WindowStartupLocation.Manual;
        Bar.Top = screenH - barH;
        Bar.Left = double.IsNaN(barLeft) ? screenW - 360 : barLeft;   // a la izquierda de la bandeja

        hover = new Border();
        hover.CornerRadius = new CornerRadius(4);
        hover.Margin = new Thickness(0, 4, 0, 4);
        hover.Background = Brushes.Transparent;

        label = new StackPanel();
        label.VerticalAlignment = VerticalAlignment.Center;
        label.HorizontalAlignment = HorizontalAlignment.Center;
        lCasa = Text("Dolar", 11, fgSub);
        lCasa.HorizontalAlignment = HorizontalAlignment.Center;
        lPrec = Text("...", 13, fgMain);
        lPrec.FontWeight = FontWeights.SemiBold;
        lArrow = Text("", 10, fgSub);
        lArrow.Margin = new Thickness(4, 0, 0, 0);
        lArrow.VerticalAlignment = VerticalAlignment.Center;
        var priceRow = new StackPanel();
        priceRow.Orientation = Orientation.Horizontal;
        priceRow.HorizontalAlignment = HorizontalAlignment.Center;
        priceRow.Children.Add(lPrec);
        priceRow.Children.Add(lArrow);
        label.Children.Add(lCasa);
        label.Children.Add(priceRow);
        hover.Child = label;
        Bar.Content = hover;

        Bar.MouseEnter += delegate { hover.Background = hoverBg; };
        Bar.MouseLeave += delegate { hover.Background = Brushes.Transparent; };
        Bar.SourceInitialized += delegate { MakeToolWindow(Bar); };

        Bar.MouseLeftButtonDown += delegate
        {
            double before = Bar.Left;
            Bar.DragMove();
            Bar.Top = screenH - barH;            // solo se mueve en horizontal
            if (Math.Abs(Bar.Left - before) < 2)
            {
                Bar.Left = before;
                if (det.IsVisible) det.Hide(); else ShowDetail();
            }
            else
            {
                barLeft = Bar.Left;
                SaveConfig();
            }
        };

        var menu = new ContextMenu();
        var miRefresh = new MenuItem(); miRefresh.Header = "Actualizar";
        var miQuit = new MenuItem(); miQuit.Header = "Salir";
        miRefresh.Click += delegate { Update(); };
        miQuit.Click += delegate { quitting = true; det.Close(); Bar.Close(); };
        menu.Items.Add(miRefresh);
        menu.Items.Add(new Separator());
        menu.Items.Add(miQuit);
        Bar.ContextMenu = menu;
    }

    // ------------------------------------------------------------ detalle
    void BuildDetail()
    {
        det = new Window();
        det.Title = "Dolar";
        det.WindowStyle = WindowStyle.None;
        det.AllowsTransparency = true;
        det.Background = Brushes.Transparent;
        det.ResizeMode = ResizeMode.NoResize;
        det.SizeToContent = SizeToContent.WidthAndHeight;
        det.ShowInTaskbar = false;
        det.Topmost = true;
        det.WindowStartupLocation = WindowStartupLocation.Manual;

        var card = new Border();
        card.CornerRadius = new CornerRadius(10);
        card.Background = B("#F21E1F24");
        card.BorderBrush = B("#33FFFFFF");
        card.BorderThickness = new Thickness(1);
        card.Padding = new Thickness(14, 10, 14, 10);

        var root = new StackPanel();

        // encabezado
        var header = new DockPanel();
        header.Margin = new Thickness(0, 0, 0, 6);
        var close = new Border();
        close.Width = 22; close.Height = 22; close.CornerRadius = new CornerRadius(4);
        close.Margin = new Thickness(10, 0, 0, 0);
        close.Background = Brushes.Transparent;
        close.Cursor = Cursors.Hand;
        var x = Text("✕", 11, B("#B8BCC4"));
        x.HorizontalAlignment = HorizontalAlignment.Center;
        x.VerticalAlignment = VerticalAlignment.Center;
        close.Child = x;
        close.MouseEnter += delegate { close.Background = B("#26FFFFFF"); };
        close.MouseLeave += delegate { close.Background = Brushes.Transparent; };
        close.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; det.Hide(); };
        DockPanel.SetDock(close, Dock.Right);
        header.Children.Add(close);

        var title = Text("USD / ARS", 13, Brushes.White);
        title.FontWeight = FontWeights.SemiBold;
        title.VerticalAlignment = VerticalAlignment.Center;
        header.Children.Add(title);

        status = Text("", 11, B("#8A8F98"));
        status.HorizontalAlignment = HorizontalAlignment.Right;
        status.VerticalAlignment = VerticalAlignment.Center;
        status.Margin = new Thickness(16, 0, 0, 0);
        header.Children.Add(status);
        root.Children.Add(header);

        // tabla
        table = new Grid();
        for (int i = 0; i < 4; i++) table.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        root.Children.Add(table);

        // separador + opciones
        var sep = new Border();
        sep.Height = 1; sep.Background = B("#26FFFFFF"); sep.Margin = new Thickness(0, 10, 0, 8);
        root.Children.Add(sep);

        var settings = new Grid();
        settings.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        settings.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        settings.RowDefinitions.Add(new RowDefinition());
        settings.RowDefinitions.Add(new RowDefinition());
        rotPanel = AddSettingRow(settings, 0, "Rotar cada");
        refPanel = AddSettingRow(settings, 1, "Actualizar cada");
        root.Children.Add(settings);

        BuildOptions(rotPanel, RotateOptions, "s", true);
        BuildOptions(refPanel, RefreshOptions, " min", false);

        card.Child = root;
        det.Content = card;

        det.SourceInitialized += delegate { MakeToolWindow(det); };
        det.KeyDown += delegate(object s, KeyEventArgs e) { if (e.Key == Key.Escape) det.Hide(); };
        det.IsVisibleChanged += delegate { if (!det.IsVisible) TrimMemory(); };   // al cerrar el panel
        det.MouseLeftButtonDown += delegate { det.DragMove(); };
        det.Closing += delegate(object s, System.ComponentModel.CancelEventArgs e)
        {
            if (!quitting) { e.Cancel = true; det.Hide(); }
        };
    }

    StackPanel AddSettingRow(Grid g, int row, string caption)
    {
        var t = Text(caption, 12, B("#8A8F98"));
        t.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetRow(t, row);
        g.Children.Add(t);
        var p = new StackPanel();
        p.Orientation = Orientation.Horizontal;
        p.HorizontalAlignment = HorizontalAlignment.Right;
        p.Margin = new Thickness(12, 2, 0, 2);
        Grid.SetRow(p, row); Grid.SetColumn(p, 1);
        g.Children.Add(p);
        return p;
    }

    void BuildOptions(StackPanel panel, int[] values, string suffix, bool isRotate)
    {
        foreach (int v in values)
        {
            var chip = new Border();
            chip.CornerRadius = new CornerRadius(4);
            chip.Padding = new Thickness(8, 2, 8, 2);
            chip.Margin = new Thickness(4, 0, 0, 0);
            chip.Cursor = Cursors.Hand;
            chip.Child = Text(v + suffix, 12, Brushes.White);
            chip.Tag = (double)v;
            int value = v;
            chip.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e)
            {
                e.Handled = true;    // que no arrastre la ventana
                if (isRotate)
                {
                    rotateSeconds = value;
                    tRot.Interval = TimeSpan.FromSeconds(value);
                    tRot.Stop(); tRot.Start();
                }
                else
                {
                    refreshMinutes = value;
                    tData.Interval = TimeSpan.FromMinutes(value);
                    tData.Stop(); tData.Start();
                }
                SaveConfig();
                PaintOptions(panel, isRotate ? rotateSeconds : refreshMinutes);
            };
            panel.Children.Add(chip);
        }
        PaintOptions(panel, isRotate ? rotateSeconds : refreshMinutes);
    }

    static readonly Brush ChipOn = B("#4ADE80"), ChipOff = B("#1AFFFFFF"), ChipTextOn = B("#0B1A10"), ChipTextOff = B("#C9CDD4");

    void PaintOptions(StackPanel panel, double selected)
    {
        foreach (Border c in panel.Children)
        {
            bool sel = (double)c.Tag == selected;
            var t = (TextBlock)c.Child;
            c.Background = sel ? ChipOn : ChipOff;
            t.Foreground = sel ? ChipTextOn : ChipTextOff;
            t.FontWeight = sel ? FontWeights.SemiBold : FontWeights.Normal;
        }
    }

    void AddCell(string text, int row, int col, Brush fg, bool bold, bool right)
    {
        var t = Text(text, 13, fg);
        t.Margin = col > 0 ? new Thickness(18, 2, 0, 2) : new Thickness(0, 2, 0, 2);
        if (bold) t.FontWeight = FontWeights.SemiBold;
        if (right) t.HorizontalAlignment = HorizontalAlignment.Right;
        Grid.SetRow(t, row); Grid.SetColumn(t, col);
        table.Children.Add(t);
    }

    static readonly Brush CHeader = B("#8A8F98"), CName = B("#C9CDD4"), CBuy = B("#B8BCC4"), CSell = B("#FFFFFF"),
                          CError = B("#F87171"), CUp = B("#F87171"), CDown = B("#4ADE80");

    // -1 baja, 0 igual, 1 sube, null sin referencia
    int? Trend(string casa, double now, out double pct, out double prev)
    {
        pct = 0; prev = 0;
        double[] p;
        if (!prevClose.TryGetValue(casa, out p) || p[0] <= 0) return null;
        prev = p[0];
        pct = (now - prev) / prev * 100;
        if (Math.Abs(now - prev) < 0.005) return 0;
        return now > prev ? 1 : -1;
    }

    void RenderDetail()
    {
        table.Children.Clear();
        table.RowDefinitions.Clear();
        int row = 0;
        table.RowDefinitions.Add(new RowDefinition());
        AddCell("Compra", row, 1, CHeader, false, true);
        AddCell("Venta", row, 2, CHeader, false, true);
        AddCell("Var.", row, 3, CHeader, false, true);
        for (int i = 0; i < DetKeys.Length; i++)
        {
            double[] q;
            if (!data.TryGetValue(DetKeys[i], out q)) continue;
            row++;
            table.RowDefinitions.Add(new RowDefinition());
            AddCell(DetNames[i], row, 0, CName, false, false);
            AddCell("$ " + q[0].ToString("N2", Ars), row, 1, CBuy, false, true);
            AddCell("$ " + q[1].ToString("N2", Ars), row, 2, CSell, true, true);

            double pct, prev;
            int? t = Trend(DetKeys[i], q[1], out pct, out prev);
            if (t == null) { AddCell("–", row, 3, CHeader, false, true); continue; }
            string arrow = t > 0 ? "▲ " : t < 0 ? "▼ " : "= ";
            AddCell(arrow + Math.Abs(pct).ToString("0.0", Ars) + "%", row, 3, t > 0 ? CUp : t < 0 ? CDown : CHeader, false, true);
            var cell = (TextBlock)table.Children[table.Children.Count - 1];
            cell.ToolTip = "Cierre anterior (" + DateTime.FromOADate(prevClose[DetKeys[i]][1]).ToString("dd/MM") + "): $ " + prev.ToString("N2", Ars);
        }
    }

    // Trae el cierre del dia habil anterior de cada casa (una vez por dia)
    void LoadPrevious()
    {
        DateTime today = DateTime.Today;
        if (prevFor == today || loadingPrev) return;
        loadingPrev = true;
        ThreadPool.QueueUserWorkItem(delegate
        {
            var res = new Dictionary<string, double[]>();
            var ser = new JavaScriptSerializer();
            foreach (string casa in DetKeys)
            {
                for (int back = 1; back <= 7; back++)          // salta fines de semana y feriados
                {
                    DateTime d = today.AddDays(-back);
                    try
                    {
                        string json;
                        using (var wc = new WebClient()) { wc.Encoding = Encoding.UTF8; json = wc.DownloadString(string.Format(HistApi, casa, d)); }
                        var o = ser.Deserialize<Dictionary<string, object>>(json);
                        object v;
                        if (o != null && o.TryGetValue("venta", out v) && v != null)
                        {
                            res[casa] = new[] { Convert.ToDouble(v, CultureInfo.InvariantCulture), d.ToOADate() };
                            break;
                        }
                    }
                    catch (WebException ex)
                    {
                        var r = ex.Response as HttpWebResponse;
                        if (r == null || r.StatusCode != HttpStatusCode.NotFound) break;   // sin conexion: no seguir probando
                    }
                    catch { break; }
                }
            }
            Bar.Dispatcher.BeginInvoke(new Action(delegate
            {
                loadingPrev = false;
                if (res.Count == 0) return;                   // se reintenta en la proxima actualizacion
                prevClose = res;
                prevFor = today;
                RenderDetail();
                ShowRotation();
                TrimMemory();
            }));
        });
    }

    void ShowDetail()
    {
        det.Show();
        det.UpdateLayout();
        double left = Bar.Left + Bar.ActualWidth - det.ActualWidth;
        det.Left = Math.Max(work.Left + 8, Math.Min(left, work.Right - det.ActualWidth - 8));
        det.Top = work.Bottom - det.ActualHeight - 10;
        OnTop(det);
        det.Activate();
    }

    // ------------------------------------------------------------ datos
    void Update()
    {
        if (loading) return;
        loading = true;
        var wc = new WebClient();
        wc.Encoding = Encoding.UTF8;
        wc.DownloadStringCompleted += delegate(object s, DownloadStringCompletedEventArgs e)
        {
            loading = false;
            wc.Dispose();
            try
            {
                if (e.Error != null || e.Cancelled) throw new Exception("error");
                var list = new JavaScriptSerializer().Deserialize<List<Dictionary<string, object>>>(e.Result);
                var fresh = new Dictionary<string, double[]>();
                foreach (var d in list)
                {
                    object casa, compra, venta;
                    if (d.TryGetValue("casa", out casa) && d.TryGetValue("compra", out compra) && d.TryGetValue("venta", out venta)
                        && casa != null && compra != null && venta != null)
                        fresh[(string)casa] = new[] { Convert.ToDouble(compra, CultureInfo.InvariantCulture), Convert.ToDouble(venta, CultureInfo.InvariantCulture) };
                }
                data = fresh;
                status.Text = "act. " + DateTime.Now.ToString("HH:mm");
                status.Foreground = CHeader;
                RenderDetail();
                ShowRotation();
                LoadPrevious();
            }
            catch
            {
                status.Text = "sin conexion";
                status.Foreground = CError;
                if (data.Count == 0) { lCasa.Text = "Dolar"; lPrec.Text = "sin datos"; }
            }
            TrimMemory();
        };
        wc.DownloadStringAsync(new Uri(Api));
    }

    void ShowRotation()
    {
        if (data.Count == 0) return;
        int i = rotIdx % RotKeys.Length;
        double[] q;
        if (!data.TryGetValue(RotKeys[i], out q)) return;
        lCasa.Text = RotNames[i];
        lPrec.Text = "$ " + q[1].ToString("N0", Ars);

        double pct, prev;
        int? t = Trend(RotKeys[i], q[1], out pct, out prev);
        if (t == null)  { lArrow.Text = ""; Bar.ToolTip = null; }
        else
        {
            lArrow.Text = t > 0 ? "▲" : t < 0 ? "▼" : "=";
            lArrow.Foreground = t > 0 ? barUp : t < 0 ? barDown : fgSub;
            Bar.ToolTip = RotNames[i] + ": " + (t > 0 ? "+" : t < 0 ? "-" : "") + Math.Abs(pct).ToString("0.00", Ars)
                        + "% vs cierre anterior ($ " + prev.ToString("N2", Ars) + ")";
        }
        label.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(350)));
    }

    // ------------------------------------------------------------ config
    void LoadConfig()
    {
        try
        {
            if (!File.Exists(cfgPath)) return;
            var d = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(cfgPath));
            object v;
            if (d.TryGetValue("BarLeft", out v) && v != null) barLeft = Convert.ToDouble(v, CultureInfo.InvariantCulture);
            if (d.TryGetValue("RotateSeconds", out v) && v != null) rotateSeconds = Convert.ToDouble(v, CultureInfo.InvariantCulture);
            if (d.TryGetValue("RefreshMinutes", out v) && v != null) refreshMinutes = Convert.ToDouble(v, CultureInfo.InvariantCulture);
        }
        catch { }
    }

    void SaveConfig()
    {
        try
        {
            var inv = CultureInfo.InvariantCulture;
            var sb = new StringBuilder();
            sb.Append("{\r\n");
            if (!double.IsNaN(barLeft)) sb.Append("  \"BarLeft\": ").Append(barLeft.ToString(inv)).Append(",\r\n");
            sb.Append("  \"RotateSeconds\": ").Append(rotateSeconds.ToString(inv)).Append(",\r\n");
            sb.Append("  \"RefreshMinutes\": ").Append(refreshMinutes.ToString(inv)).Append("\r\n}");
            File.WriteAllText(cfgPath, sb.ToString());
        }
        catch { }
    }

    // ------------------------------------------------------------ ventanas
    static void MakeToolWindow(Window w)
    {
        // WS_EX_TOOLWINDOW y sin WS_EX_APPWINDOW: no aparece en Alt+Tab
        IntPtr h = new WindowInteropHelper(w).Handle;
        int ex = Native.GetWindowLong(h, -20);
        Native.SetWindowLong(h, -20, (ex | 0x80) & ~0x40000);
    }

    static void OnTop(Window w)
    {
        IntPtr h = new WindowInteropHelper(w).Handle;
        if (h != IntPtr.Zero)   // HWND_TOPMOST, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
            Native.SetWindowPos(h, new IntPtr(-1), 0, 0, 0, 0, 0x13);
    }

    static void TrimMemory()
    {
        // libera la memoria que ya no se usa (sobre todo la de arranque de WPF)
        GC.Collect();
        GC.WaitForPendingFinalizers();
        try { Native.EmptyWorkingSet(System.Diagnostics.Process.GetCurrentProcess().Handle); } catch { }
    }
}
