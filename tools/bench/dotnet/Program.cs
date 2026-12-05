// Firely's CQL-to-ELM translator (Hl7.Cql.CqlToElm), driven the way tools/bench/translator.ts drives the Reference
// Translator, so that tools/bench/compare.ts can run every translator with one protocol. Run from the repository
// root; each mode prints one JSON object on stdout. See tools/bench/jvm/src/main/java/Bench.java for the modes.
//
// The toolkit has no include resolver: a translation is handed the Library and every Library it includes, found by
// following `include` declarations through the corpus. Each translation gets a fresh CqlToolkit. The configuration is
// the toolkit's default with list promotion and demotion off, as in the Oracle profile, and its own built-in FHIR
// 4.0.1 Model Info. Dev-only: never part of cargo build.

using System.Diagnostics;
using System.Globalization;
using System.Text.RegularExpressions;
using Hl7.Cql.CqlToElm;
using Hl7.Cql.CqlToElm.Toolkit;
using Hl7.Cql.CqlToElm.Toolkit.Extensions;
using Hl7.Cql.Elm;

const string Conformance = "tests/corpus/conformance";
const string Measures = "tests/corpus/measures";
const int WarmUpLibraries = 200;
const int ChainDefines = 1_000;
const string UsingFhir = "library UsingFhir\nusing FHIR version '4.0.1'\nparameter P FHIR.Patient\n";

var Debug = Environment.GetEnvironmentVariable("BENCH_DEBUG") == "1";
var warmUps = int.TryParse(Environment.GetEnvironmentVariable("BENCH_WARM_UPS"), out var w) ? w : 1;
var config = CqlToolkitConfig.Default with { DisableListPromotion = true, DisableListDemotion = true };
var none = new Dictionary<string, string>();

switch (args[0])
{
    case "--corpus":
    {
        var texts = ConformanceTexts();
        foreach (var text in texts.Take(WarmUpLibraries)) TryTranslate(text, none);
        var start = Stopwatch.GetTimestamp();
        foreach (var text in texts) TryTranslate(text, none);
        Report(Stopwatch.GetElapsedTime(start).TotalMilliseconds);
        break;
    }
    case "--chain":
        TimeClean(DefineChain(), none);
        break;
    case "--cold":
    {
        var texts = ConformanceTexts();
        for (var i = 0; i < texts.Count; i++)
        {
            var json = TryTranslate(texts[i], none);
            if (json != null) File.WriteAllText(Path.Combine(args[1], $"{i}.json"), json.Value.Json);
        }
        Report(0);
        break;
    }
    case "--model":
        TimeClean(UsingFhir, none);
        break;
    case "--measure":
    {
        var libraries = MeasureLibraries();
        if (!libraries.TryGetValue(args[1], out var text)) { ReportFailed(); break; }
        TimeClean(text, libraries);
        break;
    }
    case "--measure-cold":
    {
        var libraries = MeasureLibraries();
        var result = libraries.TryGetValue(args[1], out var text) ? TryTranslate(text, libraries) : null;
        if (result is not { Clean: true }) { ReportFailed(); break; }
        File.WriteAllText(Path.Combine(args[2], $"{args[1]}.json"), result.Value.Json);
        Report(0);
        break;
    }
    default:
        throw new ArgumentException($"unknown mode {args[0]}");
}

// Warms up, then times one translation; reports failure instead of timing one that does not translate cleanly.
void TimeClean(string text, Dictionary<string, string> libraries)
{
    for (var i = 0; i < warmUps; i++)
    {
        if (TryTranslate(text, libraries) is not { Clean: true }) { ReportFailed(); return; }
    }
    var start = Stopwatch.GetTimestamp();
    Translate(text, libraries);
    Report(Stopwatch.GetElapsedTime(start).TotalMilliseconds);
}

(string Json, bool Clean)? TryTranslate(string text, Dictionary<string, string> libraries)
{
    try { return Translate(text, libraries); }
    catch (Exception e)
    {
        // A translator crash is data, as in translator.ts. BENCH_DEBUG=1 says why.
        if (Debug) Console.Error.WriteLine($"crashed: {e.GetType().Name}: {e.Message}");
        return null;
    }
}

(string Json, bool Clean) Translate(string text, Dictionary<string, string> libraries)
{
    var root = CqlLibraryString.Parse(text);
    var inputs = new List<CqlLibraryString> { root };
    inputs.AddRange(IncludedLibraries(text, libraries).Select(CqlLibraryString.Parse));
    var toolkit = new CqlToolkit(config: config)
        .AddCqlLibraries(inputs.ToArray())
        .TranslateToElm();
    var library = toolkit.ArtifactsById[root].ResultElmLibrary ?? throw new InvalidOperationException("no ELM");
    var errors = library.GetErrors().Where(e => e.errorSeverity == ErrorSeverity.error).ToList();
    if (Debug) foreach (var e in errors.Take(5)) Console.Error.WriteLine($"error: {e.message}");
    var clean = errors.Count == 0;
    return (library.SerializeToJson(false), clean);
}

// Every Library `text` includes, directly or not, that the corpus has, keyed by name.
static IEnumerable<string> IncludedLibraries(string text, Dictionary<string, string> libraries)
{
    var seen = new HashSet<string>();
    var pending = new Stack<string>([text]);
    while (pending.Count > 0)
    {
        foreach (Match match in Include().Matches(pending.Pop()))
        {
            var name = match.Groups["name"].Value;
            if (seen.Add(name) && libraries.TryGetValue(name, out var included))
            {
                pending.Push(included);
                yield return included;
            }
        }
    }
}

static List<string> ConformanceTexts() =>
    CqlFiles(Conformance).Select(File.ReadAllText).ToList();

static Dictionary<string, string> MeasureLibraries() =>
    CqlFiles(Measures).ToDictionary(f => Path.GetFileNameWithoutExtension(f), File.ReadAllText);

static IEnumerable<string> CqlFiles(string dir) =>
    Directory.EnumerateFiles(dir, "*.cql", SearchOption.AllDirectories).Order(StringComparer.Ordinal);

static string DefineChain()
{
    var text = new System.Text.StringBuilder("library DefineChain version '1.0.0'\n\ndefine D0: 1\n");
    for (var n = 1; n < ChainDefines; n++) text.Append($"define D{n}: D{n - 1} + 1\n");
    return text.ToString();
}

static void Report(double ms) =>
    Console.WriteLine($"{{\"ms\":{ms.ToString("F3", CultureInfo.InvariantCulture)}}}");

static void ReportFailed() => Console.WriteLine("{\"failed\":true}");

partial class Program
{
    [GeneratedRegex(@"^\s*include\s+(?:""(?<name>[^""]+)""|(?<name>[A-Za-z_][A-Za-z0-9_]*))", RegexOptions.Multiline)]
    private static partial Regex Include();
}
