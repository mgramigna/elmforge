import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ConcurrentHashMap;
import java.util.stream.Stream;
import kotlinx.io.Buffer;
import kotlinx.io.Utf8Kt;
import org.cqframework.cql.cql2elm.CqlCompilerException;
import org.cqframework.cql.cql2elm.CqlCompilerOptions;
import org.cqframework.cql.cql2elm.CqlTranslator;
import org.cqframework.cql.cql2elm.LibraryBuilder;
import org.cqframework.cql.cql2elm.LibraryManager;
import org.cqframework.cql.cql2elm.LibrarySourceProvider;
import org.cqframework.cql.cql2elm.ModelManager;
import org.cqframework.cql.cql2elm.model.Model;
import org.hl7.cql.model.ModelIdentifier;
import org.hl7.cql.model.ModelInfoProvider;
import org.hl7.cql.model.SystemModelInfoProvider;
import org.hl7.elm_modelinfo.r1.ModelInfo;
import org.hl7.elm_modelinfo.r1.serializing.XmlModelInfoReaderKt;

/**
 * The Reference Translator's JVM build, driven the way tools/bench/translator.ts drives its JS build, so that
 * tools/bench/compare.ts can run both with one protocol. Run from the repository root; each mode prints one JSON
 * object on stdout:
 *
 * <ul>
 *   <li>{@code --corpus}: (a) every Conformance Suite Library, in-process, after a warm-up.
 *   <li>{@code --chain}: (b) a Library of 1,000 defines, warmed up, then timed.
 *   <li>{@code --cold <out-dir>}: (c) every Conformance Suite Library, written as ELM JSON; the parent times the process.
 *   <li>{@code --model}: (d) a Library that only declares FHIR 4.0.1, warmed up, then timed.
 *   <li>{@code --measure <name>}: (e) one measure with its includes and its own FHIR build, warmed up, then timed.
 *   <li>{@code --measure-cold <name> <out-dir>}: (f) one measure written as ELM JSON; the parent times the process.
 * </ul>
 *
 * The options are the Oracle profile in tools/oracle/pin.ts. Each translation gets a fresh LibraryManager. (a) to (c)
 * share built models, as translator.ts does; (d) to (f) build FHIR for every translation. FHIR 4.0.1 is read from the
 * copy elmforge-cli bundles, so every compiler loads the same file. Dev-only: never part of cargo build.
 */
public final class Bench {
    private static final Path CONFORMANCE = Path.of("tests/corpus/conformance");
    private static final Path MEASURES = Path.of("tests/corpus/measures");
    private static final Path FHIR_XML = Path.of("crates/elmforge-cli/bundled/FHIR-4.0.1.xml");
    private static final int WARM_UP = 200;
    private static final int CHAIN_DEFINES = 1_000;
    /** Translations before the timed one, in (b), (d), and (e): `BENCH_WARM_UPS`, 1 by default as in translator.ts. */
    private static final int WARM_UPS = warmUps();
    private static final String USING_FHIR =
            "library UsingFhir\nusing FHIR version '4.0.1'\nparameter P FHIR.Patient\n";

    /** Built models shared by (a) to (c), like translator.ts's global model cache. */
    private static final Map<ModelIdentifier, Model> SHARED_MODELS = new ConcurrentHashMap<>();

    private Bench() {}

    private static int warmUps() {
        String value = System.getenv("BENCH_WARM_UPS");
        return value == null ? 1 : Integer.parseInt(value);
    }

    private static CqlCompilerOptions options() {
        CqlCompilerOptions options = new CqlCompilerOptions(
                CqlCompilerOptions.Options.EnableAnnotations,
                CqlCompilerOptions.Options.EnableLocators,
                CqlCompilerOptions.Options.EnableResultTypes,
                CqlCompilerOptions.Options.DisableListDemotion,
                CqlCompilerOptions.Options.DisableListPromotion);
        options.setSignatureLevel(LibraryBuilder.SignatureLevel.All);
        options.setCompatibilityLevel("1.5");
        options.setErrorLevel(CqlCompilerException.ErrorSeverity.Info);
        options.setValidateUnits(true);
        options.setEnableCqlOnly(true);
        return options;
    }

    private static Buffer source(String text) {
        Buffer buffer = new Buffer();
        Utf8Kt.writeString(buffer, text, 0, text.length());
        return buffer;
    }

    /** FHIR 4.0.1, parsed from XML on every load, as the JS harness does. */
    private static final class BundledFhir implements ModelInfoProvider {
        private final String xml;

        BundledFhir(String xml) {
            this.xml = xml;
        }

        @Override
        public ModelInfo load(ModelIdentifier id) {
            if (!"FHIR".equals(id.getId()) || (id.getVersion() != null && !"4.0.1".equals(id.getVersion()))) {
                return null;
            }
            return XmlModelInfoReaderKt.parseModelInfoXml(xml);
        }
    }

    private static String fhirXml;

    /** One translation: the translator, for its errors, and the ELM JSON it wrote. */
    private record Translation(CqlTranslator translator, String json) {
        boolean clean() {
            return translator.getErrors().isEmpty();
        }
    }

    private static Translation translate(String cql, Map<String, String> libraries, boolean freshModels)
            throws IOException {
        if (fhirXml == null) {
            fhirXml = Files.readString(FHIR_XML);
        }
        ModelManager models = freshModels ? new ModelManager() : new ModelManager(SHARED_MODELS);
        models.getModelInfoLoader().registerModelInfoProvider(new SystemModelInfoProvider());
        models.getModelInfoLoader().registerModelInfoProvider(new BundledFhir(fhirXml));
        LibraryManager manager = new LibraryManager(models, options());
        LibrarySourceProvider provider = id -> {
            String text = libraries.get(id.getId());
            return text == null ? null : source(text);
        };
        manager.getLibrarySourceLoader().registerProvider(provider);
        CqlTranslator translator = CqlTranslator.fromText(cql, manager);
        return new Translation(translator, translator.toJson());
    }

    /** Every `.cql` file under `dir`, sorted by path. */
    private static List<Path> cqlFiles(Path dir) throws IOException {
        try (Stream<Path> paths = Files.walk(dir)) {
            return paths.filter(p -> p.toString().endsWith(".cql")).sorted().toList();
        }
    }

    private static List<String> conformance() throws IOException {
        List<String> texts = new ArrayList<>();
        for (Path file : cqlFiles(CONFORMANCE)) {
            texts.add(Files.readString(file));
        }
        return texts;
    }

    private static Map<String, String> measureLibraries() throws IOException {
        Map<String, String> libraries = new TreeMap<>();
        for (Path file : cqlFiles(MEASURES)) {
            String name = file.getFileName().toString();
            libraries.put(name.substring(0, name.length() - ".cql".length()), Files.readString(file));
        }
        return libraries;
    }

    private static String defineChain() {
        StringBuilder text = new StringBuilder("library DefineChain version '1.0.0'\n\ndefine D0: 1\n");
        for (int n = 1; n < CHAIN_DEFINES; n++) {
            text.append("define D").append(n).append(": D").append(n - 1).append(" + 1\n");
        }
        return text.toString();
    }

    /** Warms up with translations that must succeed, so that a broken one is reported rather than timed. */
    private static boolean warmUp(String cql, Map<String, String> libraries, boolean freshModels) {
        for (int i = 0; i < WARM_UPS; i++) {
            try {
                if (!translate(cql, libraries, freshModels).clean()) {
                    return false;
                }
            } catch (Exception | StackOverflowError e) {
                return false;
            }
        }
        return true;
    }

    private static void report(double ms) {
        System.out.printf("{\"ms\":%.3f}%n", ms);
    }

    private static void reportFailed() {
        System.out.println("{\"failed\":true}");
    }

    public static void main(String[] args) throws IOException {
        Map<String, String> none = Map.of();
        switch (args[0]) {
            case "--corpus" -> {
                List<String> texts = conformance();
                for (String text : texts.subList(0, Math.min(WARM_UP, texts.size()))) {
                    tryTranslate(text);
                }
                long start = System.nanoTime();
                for (String text : texts) {
                    tryTranslate(text);
                }
                report((System.nanoTime() - start) / 1e6);
            }
            case "--chain" -> {
                String text = defineChain();
                if (!warmUp(text, none, false)) {
                    reportFailed();
                    return;
                }
                long start = System.nanoTime();
                translate(text, none, false);
                report((System.nanoTime() - start) / 1e6);
            }
            case "--cold" -> {
                Path out = Path.of(args[1]);
                List<String> texts = conformance();
                for (int i = 0; i < texts.size(); i++) {
                    try {
                        Files.writeString(out.resolve(i + ".json"), translate(texts.get(i), none, false).json());
                    } catch (Exception | StackOverflowError e) {
                        // A translator crash is data, as in translator.ts: the Library is skipped.
                    }
                }
                report(0);
            }
            case "--model", "--measure" -> {
                boolean measure = args[0].equals("--measure");
                Map<String, String> libraries = measure ? measureLibraries() : none;
                String text = measure ? libraries.get(args[1]) : USING_FHIR;
                if (text == null || !warmUp(text, libraries, true)) {
                    reportFailed();
                    return;
                }
                long start = System.nanoTime();
                translate(text, libraries, true);
                report((System.nanoTime() - start) / 1e6);
            }
            case "--measure-cold" -> {
                Map<String, String> libraries = measureLibraries();
                String text = libraries.get(args[1]);
                Translation translation = text == null ? null : translate(text, libraries, true);
                if (translation == null || !translation.clean()) {
                    reportFailed();
                    return;
                }
                Files.writeString(Path.of(args[2]).resolve(args[1] + ".json"), translation.json(),
                        StandardCharsets.UTF_8);
                report(0);
            }
            default -> throw new IllegalArgumentException("unknown mode " + args[0]);
        }
    }

    private static void tryTranslate(String text) {
        try {
            translate(text, Map.of(), false);
        } catch (Exception | StackOverflowError e) {
            // A translator crash is data, as in translator.ts.
        }
    }
}
