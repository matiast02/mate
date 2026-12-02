# Cotizacion del dolar en la barra de tareas (fuente: https://dolarapi.com)
# - En la barra rota entre Oficial, Blue y MEP.
# - Click: abre/cierra el detalle con todas las cotizaciones.
# - Arrastrar (horizontal): mover dentro de la barra. Click derecho: actualizar / salir.

Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$ConfigPath = Join-Path $PSScriptRoot 'config.json'

# Configuracion (se cambia desde la ventana de detalle y se guarda en config.json)
$script:cfg = @{ BarLeft = $null; RotateSeconds = 4; RefreshMinutes = 5 }
if (Test-Path $ConfigPath) {
    try {
        $saved = Get-Content $ConfigPath -Raw | ConvertFrom-Json
        foreach ($k in @($script:cfg.Keys)) { if ($null -ne $saved.$k) { $script:cfg[$k] = [double]$saved.$k } }
    } catch {}
}
function Save-Config { $script:cfg | ConvertTo-Json | Set-Content $ConfigPath -Encoding UTF8 }

$RotateOptions  = 3, 5, 10, 30          # segundos
$RefreshOptions = 1, 5, 15, 30          # minutos

# casas que rotan en la barra
$Rotan = [ordered]@{ oficial = 'Oficial'; blue = 'Blue'; bolsa = 'MEP' }
# casas del detalle
$Casas = [ordered]@{
    oficial = 'Oficial'; blue = 'Blue'; bolsa = 'MEP'
    contadoconliqui = 'CCL'; cripto = 'Cripto'; tarjeta = 'Tarjeta'
}

$ars   = [Globalization.CultureInfo]::GetCultureInfo('es-AR')
$conv  = [Windows.Media.BrushConverter]::new()
function Get-Brush($hex) { $conv.ConvertFromString($hex) }

# Tema de la barra (claro / oscuro)
$light = $false
try { $light = (Get-ItemPropertyValue 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' SystemUsesLightTheme) -eq 1 } catch {}
$fgMain = if ($light) { '#1B1B1B' } else { '#FFFFFF' }
$fgSub  = if ($light) { '#5F5F5F' } else { '#B8BCC4' }

# Ventana "duena" oculta: hace que las ventanas del widget no aparezcan en Alt+Tab
$owner = New-Object Windows.Window -Property @{
    WindowStyle = 'ToolWindow'; ShowInTaskbar = $false; Width = 0; Height = 0
    Left = -10000; Top = -10000; WindowStartupLocation = 'Manual'; ShowActivated = $false
}
$owner.Show(); $owner.Hide()

function Set-OnTop($win) {
    # re-aplicar Topmost la vuelve a poner encima de la barra de tareas
    $win.Topmost = $false; $win.Topmost = $true
}

# ---------------------------------------------------------------- barra
[xml]$barXaml = @"
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="Dolar barra" WindowStyle="None" AllowsTransparency="True" Background="#01000000"
        ResizeMode="NoResize" ShowInTaskbar="False" Topmost="True" Width="92" Cursor="Hand">
  <Border x:Name="Hover" CornerRadius="4" Margin="0,4" Background="Transparent">
    <StackPanel x:Name="Label" VerticalAlignment="Center" HorizontalAlignment="Center">
      <TextBlock x:Name="Casa"   Foreground="$fgSub"  FontSize="11" FontFamily="Segoe UI" HorizontalAlignment="Center" Text="Dolar"/>
      <TextBlock x:Name="Precio" Foreground="$fgMain" FontSize="13" FontFamily="Segoe UI" FontWeight="SemiBold" HorizontalAlignment="Center" Text="..."/>
    </StackPanel>
  </Border>
</Window>
"@
$bar    = [Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $barXaml))
$hover  = $bar.FindName('Hover')
$label  = $bar.FindName('Label')
$lCasa  = $bar.FindName('Casa')
$lPrec  = $bar.FindName('Precio')

$screenW  = [Windows.SystemParameters]::PrimaryScreenWidth
$screenH  = [Windows.SystemParameters]::PrimaryScreenHeight
$workArea = [Windows.SystemParameters]::WorkArea
$barH     = [Math]::Max(40, $screenH - $workArea.Bottom)   # alto de la barra de tareas (abajo)

$bar.WindowStartupLocation = 'Manual'
$bar.Height = $barH
$bar.Top    = $screenH - $barH
$bar.Left   = if ($script:cfg.BarLeft) { $script:cfg.BarLeft } else { $screenW - 360 }   # a la izquierda de la bandeja

$hoverBg = if ($light) { '#14000000' } else { '#1AFFFFFF' }
$bar.Add_MouseEnter({ $hover.Background = Get-Brush $hoverBg })
$bar.Add_MouseLeave({ $hover.Background = 'Transparent' })

# ---------------------------------------------------------------- detalle
[xml]$detXaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="Dolar" WindowStyle="None" AllowsTransparency="True" Background="Transparent"
        ResizeMode="NoResize" SizeToContent="WidthAndHeight" ShowInTaskbar="False" Topmost="True">
  <Border CornerRadius="10" Background="#F21E1F24" BorderBrush="#33FFFFFF" BorderThickness="1" Padding="14,10">
    <StackPanel>
      <DockPanel Margin="0,0,0,6">
        <Button x:Name="Cerrar" DockPanel.Dock="Right" Content="&#x2715;" Width="22" Height="22" Margin="10,0,0,0"
                Foreground="#B8BCC4" Background="Transparent" BorderThickness="0" Cursor="Hand" FontSize="11"/>
        <TextBlock Text="USD / ARS" Foreground="#FFFFFF" FontSize="13" FontWeight="SemiBold" FontFamily="Segoe UI" VerticalAlignment="Center"/>
        <TextBlock x:Name="Status" Foreground="#8A8F98" FontSize="11" FontFamily="Segoe UI"
                   HorizontalAlignment="Right" VerticalAlignment="Center" Margin="16,0,0,0"/>
      </DockPanel>
      <Grid x:Name="Table">
        <Grid.ColumnDefinitions>
          <ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/>
        </Grid.ColumnDefinitions>
      </Grid>
      <Border Height="1" Background="#26FFFFFF" Margin="0,10,0,8"/>
      <Grid x:Name="Settings">
        <Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition Width="*"/></Grid.ColumnDefinitions>
        <Grid.RowDefinitions><RowDefinition/><RowDefinition/></Grid.RowDefinitions>
        <TextBlock Grid.Row="0" Text="Rotar cada" Foreground="#8A8F98" FontSize="12" FontFamily="Segoe UI" VerticalAlignment="Center"/>
        <StackPanel Grid.Row="0" Grid.Column="1" x:Name="RotOpts" Orientation="Horizontal" HorizontalAlignment="Right" Margin="12,2,0,2"/>
        <TextBlock Grid.Row="1" Text="Actualizar cada" Foreground="#8A8F98" FontSize="12" FontFamily="Segoe UI" VerticalAlignment="Center"/>
        <StackPanel Grid.Row="1" Grid.Column="1" x:Name="RefOpts" Orientation="Horizontal" HorizontalAlignment="Right" Margin="12,2,0,2"/>
      </Grid>
    </StackPanel>
  </Border>
</Window>
'@
$det    = [Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $detXaml))
$table  = $det.FindName('Table')
$status = $det.FindName('Status')
$det.WindowStartupLocation = 'Manual'
$det.FindName('Cerrar').Add_Click({ $det.Hide() })
$det.Add_KeyDown({ if ($_.Key -eq 'Escape') { $det.Hide() } })
$det.Add_MouseLeftButtonDown({ $det.DragMove() })
$det.Add_Closing({ if (-not $script:quitting) { $_.Cancel = $true; $det.Hide() } })

function Add-Cell($text, $row, $col, $color, [switch]$Bold, [switch]$Right) {
    $tb = New-Object Windows.Controls.TextBlock
    $tb.Text = $text; $tb.FontFamily = 'Segoe UI'; $tb.FontSize = 13
    $tb.Foreground = Get-Brush $color
    $tb.Margin = if ($col -gt 0) { '18,2,0,2' } else { '0,2,0,2' }
    if ($Bold)  { $tb.FontWeight = 'SemiBold' }
    if ($Right) { $tb.HorizontalAlignment = 'Right' }
    [Windows.Controls.Grid]::SetRow($tb, $row); [Windows.Controls.Grid]::SetColumn($tb, $col)
    [void]$table.Children.Add($tb)
}

function Render-Detail {
    $table.Children.Clear(); $table.RowDefinitions.Clear()
    $row = 0
    $table.RowDefinitions.Add((New-Object Windows.Controls.RowDefinition))
    Add-Cell 'Compra' $row 1 '#8A8F98' -Right
    Add-Cell 'Venta'  $row 2 '#8A8F98' -Right
    foreach ($casa in $Casas.Keys) {
        $q = $script:data | Where-Object { $_.casa -eq $casa } | Select-Object -First 1
        if (-not $q) { continue }
        $row++
        $table.RowDefinitions.Add((New-Object Windows.Controls.RowDefinition))
        Add-Cell $Casas[$casa] $row 0 '#C9CDD4'
        Add-Cell ('$ ' + ([double]$q.compra).ToString('N2', $ars)) $row 1 '#E6E8EB' -Right
        Add-Cell ('$ ' + ([double]$q.venta).ToString('N2', $ars))  $row 2 '#4ADE80' -Bold -Right
    }
}

function Show-Detail {
    $det.Show()
    $det.UpdateLayout()
    $left = $bar.Left + $bar.ActualWidth - $det.ActualWidth
    $det.Left = [Math]::Max($workArea.Left + 8, [Math]::Min($left, $workArea.Right - $det.ActualWidth - 8))
    $det.Top  = $workArea.Bottom - $det.ActualHeight - 10
    Set-OnTop $det
    [void]$det.Activate()
}

# ---------------------------------------------------------------- datos
$script:data = @()
$script:rotIdx = 0
$script:quitting = $false

function Update-Quotes {
    try {
        $wc = New-Object Net.WebClient
        $wc.Encoding = [Text.Encoding]::UTF8
        $script:data = $wc.DownloadString('https://dolarapi.com/v1/dolares') | ConvertFrom-Json
        $wc.Dispose()
        $status.Text = 'act. ' + (Get-Date).ToString('HH:mm')
        $status.Foreground = Get-Brush '#8A8F98'
        Render-Detail
        Show-Rotation
    } catch {
        $status.Text = 'sin conexion'
        $status.Foreground = Get-Brush '#F87171'
        if (-not $script:data) { $lCasa.Text = 'Dolar'; $lPrec.Text = 'sin datos' }
    }
}

function Show-Rotation {
    if (-not $script:data) { return }
    $keys = @($Rotan.Keys)
    $casa = $keys[$script:rotIdx % $keys.Count]
    $q = $script:data | Where-Object { $_.casa -eq $casa } | Select-Object -First 1
    if (-not $q) { return }
    $lCasa.Text = $Rotan[$casa]
    $lPrec.Text = '$ ' + ([double]$q.venta).ToString('N0', $ars)
    $fade = New-Object Windows.Media.Animation.DoubleAnimation 0, 1, ([TimeSpan]::FromMilliseconds(350))
    $label.BeginAnimation([Windows.UIElement]::OpacityProperty, $fade)
}

# ---------------------------------------------------------------- interaccion barra
$bar.Add_MouseLeftButtonDown({
    $before = $bar.Left
    $bar.DragMove()
    $bar.Top = $screenH - $barH          # solo se mueve en horizontal
    if ([Math]::Abs($bar.Left - $before) -lt 2) {
        $bar.Left = $before
        if ($det.IsVisible) { $det.Hide() } else { Show-Detail }
    } else {
        $script:cfg.BarLeft = $bar.Left
        Save-Config
    }
})

$menu = New-Object Windows.Controls.ContextMenu
$miRefresh = New-Object Windows.Controls.MenuItem -Property @{ Header = 'Actualizar' }
$miQuit    = New-Object Windows.Controls.MenuItem -Property @{ Header = 'Salir' }
$miRefresh.Add_Click({ Update-Quotes })
$miQuit.Add_Click({ $script:quitting = $true; $det.Close(); $bar.Close() })
[void]$menu.Items.Add($miRefresh)
[void]$menu.Items.Add((New-Object Windows.Controls.Separator))
[void]$menu.Items.Add($miQuit)
$bar.ContextMenu = $menu

# ---------------------------------------------------------------- timers
$tData = New-Object Windows.Threading.DispatcherTimer
$tData.Interval = [TimeSpan]::FromMinutes($script:cfg.RefreshMinutes)
$tData.Add_Tick({ Update-Quotes })

$tRot = New-Object Windows.Threading.DispatcherTimer
$tRot.Interval = [TimeSpan]::FromSeconds($script:cfg.RotateSeconds)
$tRot.Add_Tick({ $script:rotIdx++; Show-Rotation })

# ---------------------------------------------------------------- opciones (botones tipo "chip")
function Paint-Options($panel) {
    foreach ($c in $panel.Children) {
        $sel = $c.Tag.Value -eq $script:cfg[$c.Tag.Key]
        $c.Background       = Get-Brush $(if ($sel) { '#4ADE80' } else { '#1AFFFFFF' })
        $c.Child.Foreground = Get-Brush $(if ($sel) { '#0B1A10' } else { '#C9CDD4' })
        $c.Child.FontWeight = if ($sel) { 'SemiBold' } else { 'Normal' }
    }
}

function New-OptionRow($panel, $values, $suffix, $cfgKey, $timer, $unit) {
    foreach ($v in $values) {
        $chip = New-Object Windows.Controls.Border
        $chip.CornerRadius = 4; $chip.Padding = '8,2'; $chip.Margin = '4,0,0,0'; $chip.Cursor = 'Hand'
        $txt = New-Object Windows.Controls.TextBlock
        $txt.Text = "$v$suffix"; $txt.FontFamily = 'Segoe UI'; $txt.FontSize = 12
        $chip.Child = $txt
        $chip.Tag = @{ Value = [double]$v; Key = $cfgKey; Timer = $timer; Unit = $unit; Panel = $panel }
        $chip.Add_MouseLeftButtonDown({
            param($s, $e)
            $e.Handled = $true                       # que no arrastre la ventana
            $t = $s.Tag
            $script:cfg[$t.Key] = $t.Value
            Save-Config
            $t.Timer.Interval = if ($t.Unit -eq 's') { [TimeSpan]::FromSeconds($t.Value) } else { [TimeSpan]::FromMinutes($t.Value) }
            $t.Timer.Stop(); $t.Timer.Start()
            Paint-Options $t.Panel
        })
        [void]$panel.Children.Add($chip)
    }
    Paint-Options $panel
}
New-OptionRow $det.FindName('RotOpts') $RotateOptions  's'    'RotateSeconds'  $tRot  's'
New-OptionRow $det.FindName('RefOpts') $RefreshOptions ' min' 'RefreshMinutes' $tData 'm'

# la barra de tareas tapa ventanas "topmost" al hacerle click: reafirmamos cada segundo
$tTop = New-Object Windows.Threading.DispatcherTimer
$tTop.Interval = [TimeSpan]::FromSeconds(1)
$tTop.Add_Tick({ Set-OnTop $bar; if ($det.IsVisible) { Set-OnTop $det } })

$bar.Owner = $owner
$det.Owner = $owner
$bar.Add_Loaded({
    Update-Quotes
    $tData.Start(); $tRot.Start(); $tTop.Start()
})

$app = New-Object Windows.Application
$app.ShutdownMode = 'OnMainWindowClose'
[void]$app.Run($bar)
