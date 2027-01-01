"Usage: aos [COMMAND [ARGUMENT...]]\n\
\n\
Runs a command of anyOS for the user who is signed in, for example:\n\
  aos sysinfo\n\
  aos ls -l /Applications\n\
Without a command it opens the shell of anyOS.\n\
\n\
The command starts in the same folder, so relative names mean the same files.\n\
Names that begin with / are those of anyOS and are not translated, for example\n\
/Users/NAME/Documents. Names such as C:\\Users or /home/NAME do not exist there.\n\
\n\
  aos sudo COMMAND   run a program of the system as root, with the password\n\
                     of an administrator\n\
  aos --help         this text\n"
