//! Address arithmetic only. This module never enumerates or probes a network.
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};
#[derive(Debug, PartialEq, Eq)]
pub struct Subnet {
    pub address: IpAddr,
    pub prefix: u8,
    pub network: IpAddr,
    pub last: IpAddr,
    pub first_host: IpAddr,
    pub last_host: IpAddr,
    pub host_bits: u8,
}
pub fn calculate(input: &str) -> Result<Subnet, &'static str> {
    let input=input.trim();
    let (address, prefix) = input.split_once('/').or_else(|| input.split_once(char::is_whitespace)).ok_or("Enter an address with prefix, e.g. 192.168.1.20/24")?;
    let address: IpAddr = address.parse().map_err(|_| "Invalid IP address")?;
    let prefix: u8 = if prefix.contains('.') {
        if !address.is_ipv4() {return Err("An IPv4 mask needs an IPv4 address");}
        let mask:u32=prefix.trim().parse::<Ipv4Addr>().map(u32::from).map_err(|_|"Invalid network mask")?;
        let inverse=!mask;
        if inverse & inverse.wrapping_add(1)!=0 {return Err("The network mask is not contiguous");}
        mask.count_ones() as u8
    } else {prefix.trim().parse().map_err(|_| "Invalid prefix")?};
    let bits = if address.is_ipv4() { 32 } else { 128 };
    if prefix > bits { return Err("Prefix outside the address range"); }
    let host_bits = bits - prefix;
    let (network, last, first_host, last_host) = match address {
        IpAddr::V4(ip) => {
            let mask = if prefix == 0 { 0 } else { u32::MAX << host_bits };
            let n = u32::from(ip) & mask;
            let l = n | !mask;
            let usable = prefix < 31;
            (IpAddr::V4(Ipv4Addr::from(n)), IpAddr::V4(Ipv4Addr::from(l)), IpAddr::V4(Ipv4Addr::from(n + u32::from(usable))), IpAddr::V4(Ipv4Addr::from(l - u32::from(usable))))
        }
        IpAddr::V6(ip) => {
            let mask = if prefix == 0 { 0 } else { u128::MAX << host_bits };
            let n = u128::from(ip) & mask;
            let l = n | !mask;
            (IpAddr::V6(Ipv6Addr::from(n)), IpAddr::V6(Ipv6Addr::from(l)), IpAddr::V6(Ipv6Addr::from(n)), IpAddr::V6(Ipv6Addr::from(l)))
        }
    };
    Ok(Subnet { address, prefix, network, last, first_host, last_host, host_bits })
}

/// Map a known address to a bounded overview bin without enumerating the range.
pub fn bin(subnet:&Subnet,address:IpAddr)->Option<u8>{
 let(n,last,value)=match(subnet.network,subnet.last,address){
  (IpAddr::V4(n),IpAddr::V4(l),IpAddr::V4(v))=>(u32::from(n)as u128,u32::from(l)as u128,u32::from(v)as u128),
  (IpAddr::V6(n),IpAddr::V6(l),IpAddr::V6(v))=>(u128::from(n),u128::from(l),u128::from(v)),_=>return None};
 if value<n||value>last{return None;}let span=last-n;if span==0{return Some(0);}
 let shift=(128-span.leading_zeros()).saturating_sub(64);Some((((value-n)>>shift)*255/(span>>shift))as u8)
}
