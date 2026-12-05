// The Dart `cql` package's translator, driven the way tools/bench/translator.ts drives the Reference Translator, so
// that tools/bench/compare.ts can run every translator with one protocol. Run from the repository root; each mode
// prints one JSON object on stdout. See tools/bench/jvm/src/main/java/Bench.java for the modes.
//
// `libraryFromCql` translates one Library on its own: it neither resolves nor type-checks the Libraries it includes.
// So that it handles the same source as the other translators, a measure is translated together with every Library
// it includes, each on its own, and each is written as ELM JSON. FHIR comes from the package's own built-in Model
// Info. Dev-only: never part of cargo build.
import 'dart:convert';
import 'dart:io';

import 'package:cql/cql.dart';

const conformanceDir = 'tests/corpus/conformance';
const measuresDir = 'tests/corpus/measures';
const warmUpLibraries = 200;
const chainDefines = 1000;
const usingFhir =
    "library UsingFhir\nusing FHIR version '4.0.1'\nparameter P FHIR.Patient\n";

final debug = Platform.environment['BENCH_DEBUG'] == '1';
final warmUps = int.tryParse(Platform.environment['BENCH_WARM_UPS'] ?? '') ?? 1;
final includePattern = RegExp(
  r'^\s*include\s+(?:"([^"]+)"|([A-Za-z_][A-Za-z0-9_]*))',
  multiLine: true,
);

/// One translation's ELM JSON, and whether it has no errors.
typedef Translation = ({String json, bool clean});

Translation translateOne(String text) {
  final library = libraryFromCql(text);
  final errors = (library.annotation ?? const [])
      .whereType<CqlToElmError>()
      .where((e) => e.errorSeverity == ErrorSeverity.error)
      .toList();
  if (debug) {
    for (final e in errors.take(5)) {
      stderr.writeln('error: ${e.message}');
    }
  }
  return (json: jsonEncode(library.toJson()), clean: errors.isEmpty);
}

/// The Library and every Library it includes that the corpus has, each translated on its own; the first is the root.
List<Translation> translate(String text, Map<String, String> libraries) {
  final results = [translateOne(text)];
  final seen = <String>{};
  final pending = [text];
  while (pending.isNotEmpty) {
    for (final match in includePattern.allMatches(pending.removeLast())) {
      final name = match.group(1) ?? match.group(2)!;
      final included = libraries[name];
      if (seen.add(name) && included != null) {
        pending.add(included);
        results.add(translateOne(included));
      }
    }
  }
  return results;
}

List<Translation>? tryTranslate(String text, Map<String, String> libraries) {
  try {
    return translate(text, libraries);
  } catch (e) {
    // A translator crash is data, as in translator.ts.
    if (debug) stderr.writeln('crashed: $e');
    return null;
  } on StackOverflowError catch (e) {
    if (debug) stderr.writeln('crashed: $e');
    return null;
  }
}

bool allClean(List<Translation>? results) =>
    results != null && results.every((r) => r.clean);

/// Every `.cql` file under `dir`, sorted by path.
List<File> cqlFiles(String dir) {
  final files = Directory(dir)
      .listSync(recursive: true)
      .whereType<File>()
      .where((f) => f.path.endsWith('.cql'))
      .toList()
    ..sort((a, b) => a.path.compareTo(b.path));
  return files;
}

List<String> conformance() =>
    cqlFiles(conformanceDir).map((f) => f.readAsStringSync()).toList();

Map<String, String> measureLibraries() => {
      for (final f in cqlFiles(measuresDir))
        f.uri.pathSegments.last.replaceAll(RegExp(r'\.cql$'), ''):
            f.readAsStringSync(),
    };

String defineChain() {
  final text = StringBuffer("library DefineChain version '1.0.0'\n\ndefine D0: 1\n");
  for (var n = 1; n < chainDefines; n++) {
    text.write('define D$n: D${n - 1} + 1\n');
  }
  return text.toString();
}

void report(double ms) => stdout.writeln(jsonEncode({'ms': ms}));
void reportFailed() => stdout.writeln(jsonEncode({'failed': true}));

double elapsedMs(Stopwatch watch) => watch.elapsedMicroseconds / 1000;

/// Warms up, then times one translation; reports failure instead of timing one that does not translate cleanly.
void timeClean(String text, Map<String, String> libraries) {
  for (var i = 0; i < warmUps; i++) {
    if (!allClean(tryTranslate(text, libraries))) return reportFailed();
  }
  final watch = Stopwatch()..start();
  translate(text, libraries);
  report(elapsedMs(watch));
}

void main(List<String> args) {
  final none = <String, String>{};
  switch (args[0]) {
    case '--corpus':
      final texts = conformance();
      for (final text in texts.take(warmUpLibraries)) {
        tryTranslate(text, none);
      }
      final watch = Stopwatch()..start();
      for (final text in texts) {
        tryTranslate(text, none);
      }
      report(elapsedMs(watch));
    case '--chain':
      timeClean(defineChain(), none);
    case '--cold':
      final texts = conformance();
      for (var i = 0; i < texts.length; i++) {
        final results = tryTranslate(texts[i], none);
        if (results != null) {
          File('${args[1]}/$i.json').writeAsStringSync(results.first.json);
        }
      }
      report(0);
    case '--model':
      timeClean(usingFhir, none);
    case '--measure':
      final libraries = measureLibraries();
      final text = libraries[args[1]];
      if (text == null) return reportFailed();
      timeClean(text, libraries);
    case '--measure-cold':
      final libraries = measureLibraries();
      final text = libraries[args[1]];
      final results = text == null ? null : tryTranslate(text, libraries);
      if (!allClean(results)) return reportFailed();
      for (final (i, result) in results!.indexed) {
        File('${args[2]}/${args[1]}-$i.json').writeAsStringSync(result.json);
      }
      report(0);
    default:
      throw ArgumentError('unknown mode ${args[0]}');
  }
}
