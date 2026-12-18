// Vopre.exe：只負責用隨附環境啟動程式（不開終端機視窗）。
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

[assembly: AssemblyTitle("Vopre")]
[assembly: AssemblyProduct("Vopre")]

internal static class Launcher
{
    [STAThread]
    private static void Main()
    {
        string home = AppDomain.CurrentDomain.BaseDirectory;
        string python = Path.Combine(home, @"venv\Scripts\pythonw.exe");
        if (!File.Exists(python) || !File.Exists(Path.Combine(home, ".installed")))
        {
            MessageBox.Show(NotReadyMessage(home), "Vopre",
                MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        var start = new ProcessStartInfo(python, @"src\launcher.py")
        {
            WorkingDirectory = home,
            UseShellExecute = false,
        };
        Process.Start(start);
    }

    private static string NotReadyMessage(string home)
    {
        string path = Path.Combine(home, "language.txt");
        string language = File.Exists(path) ? File.ReadAllText(path).Trim() : "";
        if (language == "en") return "Vopre is not fully installed. Please run Vopre_Setup.exe again.";
        if (language == "ja") return "インストールが完了していません。Vopre_Setup.exe をもう一度実行してください。";
        return "Vopre 還沒安裝完成，請重新執行 Vopre_Setup.exe。";
    }
}
