# The base has directories that differ only in letter case, such as Sys and sys.
use Sys::Hostname;
use Pod::Usage;
my $dir = '/usr/lib/x86_64-linux-gnu/perl/5.36';
opendir(my $d, $dir) or die "$dir: $!";
my $names = join ' ', sort grep { /^sys$/i } readdir $d;
die "directories: $names\n" if $names ne 'Sys sys';
die "sys/ioctl.ph: $!\n" if !-s "$dir/sys/ioctl.ph";
print "linux_case_names.pl: PASS\n";
