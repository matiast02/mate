# Compila DolarWidget.cs -> DolarWidget.exe con el compilador de C# que trae Windows (.NET Framework 4.x)
$ErrorActionPreference = 'Stop'
$fw  = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
$wpf = "$fw\WPF"

& "$fw\csc.exe" /nologo /target:winexe /optimize+ `
    /out:"$PSScriptRoot\DolarWidget.exe" `
    /r:"$wpf\PresentationFramework.dll" /r:"$wpf\PresentationCore.dll" /r:"$wpf\WindowsBase.dll" `
    /r:System.Xaml.dll /r:System.Web.Extensions.dll `
    "$PSScriptRoot\DolarWidget.cs"

if ($LASTEXITCODE -eq 0) { "OK -> $PSScriptRoot\DolarWidget.exe" } else { throw "Fallo la compilacion" }
