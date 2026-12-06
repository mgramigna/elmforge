## Machine

- OS: Darwin 25.6.0 arm64
- CPU: Apple M3 Max (14 threads)
- Memory: 36 GiB
- rustc 1.96.1 (31fca3adb 2026-06-26)
- Node v24.22.1

## Elmforge

baseline                                                           fastest       │ slowest       │ median        │ mean          │ samples │ iters
├─ conformance_corpus                                              36.4 ms       │ 39.12 ms      │ 37.07 ms      │ 37.46 ms      │ 20      │ 20
│                                                                  56.11 Kitem/s │ 52.21 Kitem/s │ 55.1 Kitem/s  │ 54.53 Kitem/s │         │
├─ define_chain                                                                  │               │               │               │         │
│  ╰─ 1000                                                         7.294 ms      │ 7.951 ms      │ 7.603 ms      │ 7.601 ms      │ 20      │ 20
│                                                                  137 Kitem/s   │ 125.7 Kitem/s │ 131.5 Kitem/s │ 131.5 Kitem/s │         │
├─ fhir_model_info_cached                                          9.457 µs      │ 14.66 µs      │ 9.583 µs      │ 9.901 µs      │ 20      │ 20
├─ fhir_model_info_load                                            10.66 ms      │ 11.72 ms      │ 10.79 ms      │ 10.95 ms      │ 20      │ 20
│                                                                  326.4 MB/s    │ 296.9 MB/s    │ 322.5 MB/s    │ 317.7 MB/s    │         │
├─ measure                                                                       │               │               │               │         │
│  ├─ BreastCancerScreeningsFHIR                                   16.1 ms       │ 17.76 ms      │ 16.63 ms      │ 16.7 ms       │ 20      │ 20
│  ├─ CervicalCancerScreeningFHIR                                  15.06 ms      │ 16.33 ms      │ 15.65 ms      │ 15.63 ms      │ 20      │ 20
│  ├─ ColorectalCancerScreeningsFHIR                               17.26 ms      │ 18.95 ms      │ 17.88 ms      │ 18.01 ms      │ 20      │ 20
│  ├─ DRCommunicationWithPhysicianManagingDiabetesFHIR             15.37 ms      │ 17.28 ms      │ 16.02 ms      │ 16.09 ms      │ 20      │ 20
│  ├─ DiabetesHemoglobinA1cHbA1cPoorControl9FHIR                   15.78 ms      │ 17.12 ms      │ 16.45 ms      │ 16.43 ms      │ 20      │ 20
│  ├─ DischargedonAntithromboticTherapyFHIR                        14.67 ms      │ 16.19 ms      │ 15.09 ms      │ 15.15 ms      │ 20      │ 20
│  ├─ Exam125FHIR                                                  16.51 ms      │ 17.84 ms      │ 16.88 ms      │ 16.94 ms      │ 20      │ 20
│  ├─ Exam130FHIR                                                  17.43 ms      │ 19.06 ms      │ 18.36 ms      │ 18.2 ms       │ 20      │ 20
│  ├─ FHIR347                                                      15.37 ms      │ 16.87 ms      │ 16.06 ms      │ 16.02 ms      │ 20      │ 20
│  ├─ HospitalHarmHyperglycemiainHospitalizedPatientsFHIR          15.17 ms      │ 16.75 ms      │ 15.43 ms      │ 15.51 ms      │ 20      │ 20
│  ├─ HospitalHarmSevereHypoglycemiaFHIR                           14.59 ms      │ 15.67 ms      │ 14.86 ms      │ 14.94 ms      │ 20      │ 20
│  ├─ HybridHWMFHIR                                                14.96 ms      │ 16.05 ms      │ 15.16 ms      │ 15.25 ms      │ 20      │ 20
│  ├─ HybridHWRFHIR                                                15.27 ms      │ 16.94 ms      │ 15.65 ms      │ 15.71 ms      │ 20      │ 20
│  ├─ IntensiveCareUnitVenousThromboembolismProphylaxisFHIR        18.74 ms      │ 19.89 ms      │ 18.92 ms      │ 19.07 ms      │ 20      │ 20
│  ├─ PrimaryCariesPreventionasOfferedbyPCPsincludingDentistsFHIR  14.39 ms      │ 16.78 ms      │ 14.74 ms      │ 14.91 ms      │ 20      │ 20
│  ╰─ SafeUseofOpioidsConcurrentPrescribingFHIR                    14.38 ms      │ 15.68 ms      │ 14.62 ms      │ 14.72 ms      │ 20      │ 20
├─ measure_corpus                                                  248.8 ms      │ 278 ms        │ 257.3 ms      │ 259 ms        │ 20      │ 20
│                                                                  64.3 item/s   │ 57.53 item/s  │ 62.17 item/s  │ 61.75 item/s  │         │
╰─ measure_corpus_without_narrative                                247.8 ms      │ 268.8 ms      │ 255.8 ms      │ 256 ms        │ 20      │ 20
                                                                   64.55 item/s  │ 59.5 item/s   │ 62.54 item/s  │ 62.47 item/s  │         │

cold_start                 fastest       │ slowest       │ median        │ mean          │ samples │ iters
├─ cli_cold_start          282.5 ms      │ 556 ms        │ 305.5 ms      │ 328.4 ms      │ 10      │ 10
│                          7.231 Kitem/s │ 3.674 Kitem/s │ 6.687 Kitem/s │ 6.22 Kitem/s  │         │
╰─ cli_measure_cold_start  301.8 ms      │ 324.1 ms      │ 304.8 ms      │ 307.3 ms      │ 10      │ 10
                           53.01 item/s  │ 49.35 item/s  │ 52.48 item/s  │ 52.06 item/s  │         │


## Other translators

## Translators

- `js`: Reference Translator 5.7.0, JS build, on Node v24.22.1
- `jvm`: Reference Translator 5.7.0, JVM build, on openjdk version "27.0.1.1" 2026-11-17
- `dotnet`: Firely Hl7.Cql.CqlToElm 2.19.0, on .NET SDK 10.0.404
- `dart`: fhir-fli cql 0.8.0 (Dart), on Dart SDK version: 3.14.2 (stable) (Tue Dec 1 00:07:37 2026 -0800) on "macos_arm64"

Medians of 5 samples, each in a fresh process. In-process timings follow 5 warm-up translations in the same process. (e) and (f) are the mean over the measures each translator compiled.

| Workload | Size | `js` | `jvm` | `dotnet` | `dart` |
| --- | --- | --- | --- | --- | --- |
| (a) Conformance corpus, in-process | 2,043 Libraries | 6,373 ms | 4,613 ms | 9,175 ms | 314 ms |
| (b) Define chain | 1,000 defines | 221 ms | 66 ms | 322 ms | 38 ms |
| (c) Cold start over the corpus | 2,043 Libraries | 7,037 ms | 5,549 ms | 12,730 ms | 563 ms |
| (d) FHIR Model Info load | 1 model | 211 ms | 58 ms | 10 ms | 0.02 ms |
| (e) Measure in-process, mean | per measure | 511 ms | 130 ms | 425 ms | 59 ms |
| (f) Measure cold start, mean | per measure | 978 ms | 783 ms | 1,254 ms | 140 ms |
| Measures compiled | 16 measures | 16/16 | 16/16 | 5/16 | 16/16 |

| Measure (e) In-process | `js` | `jvm` | `dotnet` | `dart` |
| --- | --- | --- | --- | --- |
| BreastCancerScreeningsFHIR | 556 ms | 147 ms | fails | 75 ms |
| CervicalCancerScreeningFHIR | 488 ms | 119 ms | fails | 56 ms |
| ColorectalCancerScreeningsFHIR | 638 ms | 186 ms | fails | 101 ms |
| DRCommunicationWithPhysicianManagingDiabetesFHIR | 462 ms | 108 ms | 416 ms | 37 ms |
| DiabetesHemoglobinA1cHbA1cPoorControl9FHIR | 546 ms | 140 ms | fails | 67 ms |
| DischargedonAntithromboticTherapyFHIR | 485 ms | 111 ms | 437 ms | 50 ms |
| Exam125FHIR | 570 ms | 146 ms | fails | 75 ms |
| Exam130FHIR | 650 ms | 181 ms | fails | 104 ms |
| FHIR347 | 436 ms | 110 ms | fails | 42 ms |
| HospitalHarmHyperglycemiainHospitalizedPatientsFHIR | 436 ms | 107 ms | 448 ms | 41 ms |
| HospitalHarmSevereHypoglycemiaFHIR | 475 ms | 100 ms | fails | 38 ms |
| HybridHWMFHIR | 450 ms | 109 ms | fails | 41 ms |
| HybridHWRFHIR | 465 ms | 116 ms | fails | 46 ms |
| IntensiveCareUnitVenousThromboembolismProphylaxisFHIR | 694 ms | 206 ms | fails | 103 ms |
| PrimaryCariesPreventionasOfferedbyPCPsincludingDentistsFHIR | 411 ms | 96 ms | 411 ms | 32 ms |
| SafeUseofOpioidsConcurrentPrescribingFHIR | 417 ms | 97 ms | 409 ms | 36 ms |

| Measure (f) Cold start | `js` | `jvm` | `dotnet` | `dart` |
| --- | --- | --- | --- | --- |
| BreastCancerScreeningsFHIR | 1,125 ms | 808 ms | fails | 172 ms |
| CervicalCancerScreeningFHIR | 907 ms | 740 ms | fails | 131 ms |
| ColorectalCancerScreeningsFHIR | 1,161 ms | 862 ms | fails | 189 ms |
| DRCommunicationWithPhysicianManagingDiabetesFHIR | 814 ms | 720 ms | 1,223 ms | 104 ms |
| DiabetesHemoglobinA1cHbA1cPoorControl9FHIR | 1,083 ms | 840 ms | fails | 159 ms |
| DischargedonAntithromboticTherapyFHIR | 930 ms | 733 ms | 1,237 ms | 125 ms |
| Exam125FHIR | 1,137 ms | 802 ms | fails | 174 ms |
| Exam130FHIR | 1,191 ms | 861 ms | fails | 191 ms |
| FHIR347 | 874 ms | 775 ms | fails | 118 ms |
| HospitalHarmHyperglycemiainHospitalizedPatientsFHIR | 930 ms | 764 ms | 1,310 ms | 119 ms |
| HospitalHarmSevereHypoglycemiaFHIR | 853 ms | 747 ms | fails | 112 ms |
| HybridHWMFHIR | 864 ms | 747 ms | fails | 112 ms |
| HybridHWRFHIR | 883 ms | 744 ms | fails | 117 ms |
| IntensiveCareUnitVenousThromboembolismProphylaxisFHIR | 1,216 ms | 916 ms | fails | 201 ms |
| PrimaryCariesPreventionasOfferedbyPCPsincludingDentistsFHIR | 814 ms | 729 ms | 1,185 ms | 101 ms |
| SafeUseofOpioidsConcurrentPrescribingFHIR | 870 ms | 734 ms | 1,314 ms | 119 ms |
