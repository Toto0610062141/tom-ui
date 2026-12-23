/* TOM UI — compatibilité Windows pour le C généré par tomc 1.6.0.
   Deux écarts du runtime C11 de tomc sous mingw-w64 (CRT msvcrt) :
   1. mkdir(chemin, mode) POSIX contre mkdir(chemin) MSVC (io.h) :
      redirection vers _mkdir.
   2. TIME_UTC / timespec_get (C11) ne sont exposés par mingw-w64
      qu'avec le CRT UCRT ; on fournit un équivalent fondé sur time()
      (précision seconde, suffisant pour l'horloge monotone du runtime :
      le code généré met déjà tv_nsec à 0 si l'appel échoue).
   Ni tomc (gelé) ni le code généré ne sont modifiés : ce fichier est
   forcé en tête par notre compilateur d'habillage tools/mingw-cc. */
#ifndef TOMUI_WINCOMPAT_H
#define TOMUI_WINCOMPAT_H
#ifdef _WIN32
#include <direct.h>
#include <time.h>
static int tomui_mkdir2(const char *p, int mode) { (void)mode; return _mkdir(p); }
#define mkdir(p, m) tomui_mkdir2((p), (m))
#ifndef _UCRT
#ifndef TIME_UTC
#define TIME_UTC 1
#endif
static int timespec_get(struct timespec *ts, int base) {
    if (base != TIME_UTC) return 0;
    ts->tv_sec = time(NULL);
    ts->tv_nsec = 0;
    return TIME_UTC;
}
#endif
#endif
#endif
