using System.Globalization;
using System.Windows.Media;

namespace SpotifyBarWidget;

enum Fit { Preencher, Ajustar, Real }

enum Corner { InferiorDireito, InferiorEsquerdo, SuperiorDireito, SuperiorEsquerdo, Oculto }

/// <summary>Tudo o que a janela Personalizar muda no fundo 3D. Porcentagens: 100 e o normal.</summary>
sealed record Design
{
    public Scenery Scenery { get; init; }
    public string File { get; init; } = "";
    public Fit Fit { get; init; }
    public int Dim { get; init; }
    public int Blur { get; init; }
    public TitleFx Fx { get; init; }
    public int NameSize { get; init; }
    public int NameX { get; init; }
    public int NameY { get; init; }
    public bool Ring { get; init; }
    public string RingText { get; init; } = "";
    public int RingSpeed { get; init; }
    public bool Orbs { get; init; }
    public int Beat { get; init; }
    public bool Panel { get; init; }
    public int PanelSize { get; init; }
    public int PanelSolid { get; init; }
    public Corner Clock { get; init; }
    public int ClockSize { get; init; }
    public bool Clip { get; init; }
    public int ClipDim { get; init; }
    public int ClipTint { get; init; }
    public int ClipSmoke { get; init; }
    public Color? Color { get; init; }
    public (int X, int Y)? Place { get; init; }

    /// <summary>Chaves que "Restaurar o padrao" apaga. Fundo, imagem e movimento ficam.</summary>
    public static readonly string[] Keys = ["fundo_ajuste", "fundo_escurecer", "fundo_desfoque", "fundo_efeito", "nome_tamanho", "nome_x", "nome_y", "anel", "anel_texto", "anel_velocidade", "esferas", "ritmo", "painel", "painel_tamanho", "painel_solidez", "relogio", "relogio_tamanho", "clipe", "clipe_escurecer", "clipe_cor", "clipe_fumaca", "fundo_cor", "fundo_lugar"];

    public static Design Load() => new()
    {
        Scenery = Settings.Scenery, File = Settings.SceneryFile ?? "", Fit = Settings.Pick("fundo_ajuste", Fit.Preencher), Dim = Settings.Num("fundo_escurecer", 0, 0, 90), Blur = Settings.Num("fundo_desfoque", 0, 0, 100),
        Fx = Settings.TitleFx, NameSize = Settings.Num("nome_tamanho", 100, 50, 130), NameX = Settings.Num("nome_x", 0, -50, 50), NameY = Settings.Num("nome_y", 0, -50, 50),
        Ring = Settings.Flag("anel"), RingText = Settings.Text("anel_texto"), RingSpeed = Settings.Num("anel_velocidade", 100, 0, 300), Orbs = Settings.Flag("esferas"), Beat = Settings.Num("ritmo", 100, 0, 150),
        Panel = Settings.Flag("painel"), PanelSize = Settings.Num("painel_tamanho", 100, 60, 170), PanelSolid = Settings.Num("painel_solidez", 100, 15, 100),
        Clock = Settings.Pick("relogio", Corner.InferiorDireito), ClockSize = Settings.Num("relogio_tamanho", 100, 50, 200),
        Clip = Settings.Flag("clipe"), ClipDim = Settings.Num("clipe_escurecer", 72, 0, 90), ClipTint = Settings.Num("clipe_cor", 20, 0, 100), ClipSmoke = Settings.Num("clipe_fumaca", 80, 0, 100),
        Color = Hex(Settings.Text("fundo_cor")), Place = Settings.BackdropPlace,
    };

    public static Color? Hex(string s) => s.TrimStart('#') is { Length: 6 } h && int.TryParse(h, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out int v)
        ? System.Windows.Media.Color.FromRgb((byte)(v >> 16), (byte)(v >> 8), (byte)v) : null;
}
