# zakuro dans PKLab

Source : https://github.com/fearkov/zakuro, commit 14e5786904727f8438600741e6b74b65be5e9f42 (version 0.2.33), licence MIT (`LICENSE`).
Caisses reprises : `zakuro-common`, `zakuro-core`, `zakuro-cpu`, `zakuro-fs`, `zakuro-gpu`. L'interface d'origine (`zakuro`) n'est pas reprise ; c'est elle qui dépendait de `github.com/fearkov/3dsrecomp`, un dépôt sans licence. Aucune dépendance ne vient de git.

Retraits :
1. Code recompilé à l'avance : `recompiled.rs`, `hints.rs`, `spin.rs`, `recomp-abi` et tous leurs appels.
2. Affichage dans une fenêtre : `backend/` (OpenGL, Vulkan, surimpression) et ses shaders. Le dessin Vulkan hors écran reste.
3. Exemples, `build.rs`, `replay.rs` et codes 60 images/s de tiers (`enhancements.txt` est vide, ces codes n'ont pas de licence).

Ajouts et corrections :
4. Exécution par lots jusqu'au prochain événement (`Config::batch`, actif par défaut).
5. JIT ARM, Thumb et VFP avec Cranelift, dans `zakuro-cpu/src/jit` (`Config::jit`, actif par défaut). S'il ne démarre pas, si son compilateur s'arrête ou si 64 régions de suite échouent, les lots prennent la suite. Un arrêt brutal (`panic`) dans la mémoire appelée par le code compilé ressort chez l'appelant au lieu de tuer le programme.
6. Suivi des pages de code écrites ou remplacées (`memory/mod.rs`), pour jeter le code compilé périmé.
7. Résultats NaN du VFP fixés à une valeur unique, pour que le JIT et l'interpréteur donnent les mêmes bits.
8. Sauvegardes par journal (`host_archive.rs`) : copie `.pending`, puis `.committed`, puis remplacement fichier par fichier, avec reprise au démarrage. Toute sauvegarde de titre est protégée, même sans fichier `.format`.
9. Un titre qui ne valide pas lui-même ses écritures est validé après environ deux secondes de jeu sans changement, et à la fermeture (`System::settle_save`).
10. Avant un formatage ou un effacement, la sauvegarde part dans `savedata-secours/<titre>/<date>`, hors de vue du jeu. Si la copie échoue, rien n'est effacé.
11. Lecture, écriture ou validation refusée par le PC : nouvelle tentative pendant une demi-seconde, erreur dans `System::host_errors`, et erreur rendue au jeu pour une écriture.
12. États sauvegardés : chemins ramenés au dossier de la partie en cours, tailles et échéances vérifiées avant usage.
13. `System::clock` et `set_clock`, `Memory::peek` et `poke`, `host::fast_cores` (cœurs rapides de Windows).
14. Une ROM plus courte que ses données (`RomFS` coupé) est refusée au chargement (`zakuro-fs/src/lib.rs`).
15. Carte graphique perdue en route (pilote redémarré) : plus aucun appel vers elle (`check` dans `raster/hardware.rs`), dessin en logiciel, puis le cœur `ctr.rs` en rouvre une. Sans cela, le pilote NVIDIA fermait le programme.
16. JIT sur Apple Silicon : `sys_icache_invalidate` après `mprotect`, puis `isb` dans le fil qui va exécuter (`zakuro-cpu/src/jit/raw.rs`, `zakuro-gpu/src/shader/jit.rs`). Tout autre processeur que x86 et Apple Silicon garde l'interpréteur ARM. Sans Hardened Runtime, rien d'autre à faire ; avec, le programme est tué au premier code compilé s'il n'a pas le droit `com.apple.security.cs.allow-unsigned-executable-memory` (`allow-jit` ne suffit pas, la mémoire n'est pas prise avec `MAP_JIT`).
17. Choix de la carte graphique (`raster/hardware.rs`, `instance.rs`) : le refus dit ce qui manque à chaque carte, et une `libMoltenVK.dylib` du paquet qui ne se charge pas donne sa propre erreur. Le test `what_draws_on_this_computer` écrit « RENDU : matériel » ou « RENDU : repli logiciel » avec la raison ; `PKLAB_EXIGE_PILOTE="MoltenVK 1.4.2"` fait échouer tout autre cas.
18. Mémoire du JIT ARM (`zakuro-cpu/src/jit/mod.rs`) : une région qui n'est plus voulue n'est plus compilée ; le code vivant des blocs surtout morts est recopié dans un bloc à part, ce qui rend la mémoire des autres ; une région s'arrête où une autre commence, au lieu d'en recopier la suite ; au-delà de 128 Mo de code (`MOST_CODE`), les régions qui ont tourné il y a le plus longtemps partent. Avant, un bloc de 32 régions restait entier tant qu'une seule vivait : l'intro de Pokémon X gardait environ six fois plus de code qu'elle n'en avait, sans plafond.

`#![allow(warnings)]` est en tête de chaque caisse. Un état sauvegardé dépend de la version `0.2.33` : ne pas la changer sans raison.
