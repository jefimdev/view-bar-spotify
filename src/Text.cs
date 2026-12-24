using System.Globalization;

namespace SpotifyBarWidget;

/// <summary>Portugues quando o Windows esta em portugues; ingles no resto.</summary>
static class Text
{
#if DEBUG
    static readonly bool Pt = !Environment.GetCommandLineArgs().Contains("--en") && CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "pt";
#else
    static readonly bool Pt = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "pt";
#endif
    public static string T(string en, string pt) => Pt ? pt : en;
}
