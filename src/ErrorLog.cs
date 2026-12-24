using System.IO;

namespace SpotifyBarWidget;

/// <summary>errors.log ao lado do programa, no maximo uns 64 KB. So data, versoes, tipo do erro e nomes de metodos:
/// a mensagem do erro fica de fora, porque pode trazer nome de musica, de pasta ou do usuario.</summary>
static class ErrorLog
{
    static readonly string FilePath = Path.Combine(AppContext.BaseDirectory, "errors.log");
    static readonly HashSet<string> Known = [];

    /// <summary>where e sempre um texto fixo do programa. O mesmo erro entra uma vez por execucao.</summary>
    public static void Write(string where, Exception? e = null)
    {
        try
        {
            var text = where;
            for (var x = e; x is not null; x = x.InnerException) text += $"\r\n{x.GetType()} 0x{x.HResult:X8}\r\n{x.StackTrace}";
            if (text.Length > 6000) text = text[..6000];
            lock (Known) if (Known.Count >= 30 || !Known.Add(text)) return;
            text = $"{DateTime.UtcNow:yyyy-MM-dd HH:mm:ss}Z v{typeof(ErrorLog).Assembly.GetName().Version} {Environment.OSVersion.Version} .NET {Environment.Version} {text}\r\n\r\n";
            for (int i = 0; i < 5; i++, Thread.Sleep(20))       // o widget e o fundo gravam o mesmo arquivo
                try
                {
                    if (new FileInfo(FilePath) is { Exists: true, Length: > 58000 }) File.Delete(FilePath);
                    File.AppendAllText(FilePath, text);
                    return;
                }
                catch (IOException) { }
        }
        catch { }
    }
}
